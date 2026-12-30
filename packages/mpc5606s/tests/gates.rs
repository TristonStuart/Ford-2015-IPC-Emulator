//! Exercise reset and run policies through actual ME register writes.
//! A request with the same source in DRUN completes one tick later.
use can::{Channel::Can1, Frame, Node, Outcome};
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};

const ME: u32 = 0xc3fdc000;
const PIT: u32 = 0xc3ff0100;
const PCTL: u32 = ME + 0xc0;
const ADC: u32 = 0xffe00000;
const CAN: u32 = 0xfffc4000;
const PANEL: u32 = 0xffe7c000;
const QUAD: u32 = 0xfffa8000;
const GAUGE: u32 = 0xffe60000;
const DMA: u32 = 0xfff44000;

fn write(m: &mut Peripherals, a: u32, v: u32, t: u64) {
    m.write(a, Word, v, t).unwrap()
}
fn enter(m: &mut Peripherals, at: u64) {
    write(m, ME + 4, 0x30005af0, at);
    write(m, ME + 4, 0x3000a50f, at);
}
fn policy(m: &mut Peripherals, mask: u32, at: u64) {
    write(m, ME + 0x80, mask, at);
    enter(m, at);
    m.advance(at + 1);
}
fn pit(m: &mut Peripherals, at: u64) {
    write(m, PIT - 256, 0, at);
    write(m, PIT, 9, at);
    write(m, PIT + 8, 1, at);
}

#[test]
fn drun_cold_reset_and_pending_policy_do_not_start_a_counter() {
    let mut m = Peripherals::new(Coverage::Strict);
    assert_eq!(m.peripheral_active(92), Some(false));
    assert_eq!(m.peripheral_active(90), None);
    pit(&mut m, 0);
    assert_eq!(m.deadline(), u64::MAX);
    m.advance(100);
    assert_eq!(m.peek(PIT + 12, Word), Some(0));
    write(&mut m, ME + 0x80, 8, 100);
    assert_eq!(m.deadline(), u64::MAX);
    enter(&mut m, 103);
    assert_eq!(m.deadline(), 104);
    // Changes after the request belong to the next transition.
    write(&mut m, ME + 0x80, 0, 103);
    m.advance(104);
    assert_eq!(m.peripheral_active(92), Some(true));
    assert_eq!(m.deadline(), 144);
    m.advance(143);
    assert_eq!(m.peek(PIT + 12, Word), Some(0));
    m.advance(144);
    assert_eq!(m.peek(PIT + 12, Word), Some(1));
    m.reset_at(ResetCause::Host, 149);
    assert_eq!(m.peripheral_active(92), Some(false));
}

#[test]
fn one_adc_group_pauses_between_sample_and_conversion_while_pit_continues() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 8);
    pit(&mut m, 0);
    m.drive_analog(32, 321);
    write(&mut m, ADC, 0, 0);
    write(&mut m, ADC + 0xa8, 1, 0);
    write(&mut m, ADC, 1 << 24, 0);
    m.advance(20);
    m.write(PCTL + 32, Byte, 1, 23).unwrap();
    enter(&mut m, 23);
    m.advance(24);
    assert_eq!(m.peripheral_active(32), Some(false));
    assert_eq!(m.peripheral_active(92), Some(true));
    m.advance(120);
    assert_eq!(m.peek(PIT + 12, Word), Some(1));
    assert_eq!(m.peek(ADC + 0x180, Word), Some(0));
    m.drive_analog(32, 400);
    write(&mut m, ME + 0x84, 8, 123);
    enter(&mut m, 123);
    m.advance(124);
    m.advance(203);
    assert_eq!(m.peek(ADC + 0x180, Word), Some(0));
    m.advance(204);
    assert_eq!(m.peek(ADC + 0x180, Word), Some(1 << 19 | 321));
}

#[test]
fn inactive_can_keeps_the_external_wire_running_and_delays_transmission() {
    let mut m = Peripherals::new(Coverage::Strict);
    for (a, v) in [
        (CAN + 4, 0x01ba2043),
        (CAN, 0x3003f),
        (CAN + 132, 55 << 18),
        (CAN + 128, 12 << 24),
    ] {
        write(&mut m, a, v, 0)
    }
    let f = Frame::new(0x134, &[4]).unwrap();
    m.enqueue(Can1, Node::Vehicle, f, 0);
    let tick = m.advance(100000);
    assert_eq!(tick.traffic.len(), 1);
    assert_eq!(tick.traffic[0].outcome, Outcome::Inactive);
    assert_eq!(m.can_stats(Can1).rate, 0);
    assert_eq!(m.peek(CAN + 128, Byte), Some(12));
    policy(&mut m, 8, 100003);
    assert_eq!(m.can_stats(Can1).rate, 500000);
    let tick = m.advance(200000);
    assert_eq!(tick.transmitted, [Frame::new(55, &[]).unwrap()]);
    assert_eq!(tick.traffic[0].transfer.start, 100005)
}

#[test]
fn scanout_and_quadspi_keep_their_remaining_pixel_and_transfer_clocks() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 8);
    for (a, v) in [
        (0xc3fe0380, 1 << 24),
        (PANEL + 0x214, 1),
        (PANEL + 0x1d8, 4 << 16 | 1),
        (PANEL + 0x1dc, 1 << 22 | 2 << 11 | 1),
        (PANEL + 0x1e0, 2 << 22 | 1 << 11 | 1),
        (PANEL + 0x1d0, 0x4001),
        (QUAD, 0x88),
        (QUAD + 0x104, 0x10035),
    ] {
        write(&mut m, a, v, 0)
    }
    policy(&mut m, 0, 31);
    assert_eq!(m.raster().unwrap().source_hz, 0);
    assert_eq!(m.deadline(), u64::MAX);
    assert!(!m.advance(10000).frame_due);
    policy(&mut m, 8, 10031);
    assert_eq!(m.deadline(), 10064);
    assert_eq!(m.raster().unwrap().source_hz, 16_000_000);
    assert_eq!(m.serial_window(0x87fffffc, Word), Some(0));
    m.advance(10064);
    assert_eq!(m.serial_window(0x87fffffc, Word), Some(0x02000000));
    assert!(!m.advance(10959).frame_due);
    assert!(m.advance(10960).frame_due);
}

#[test]
fn a_paused_gauge_period_resumes_at_the_original_phase() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 8);
    m.write(GAUGE + 2, Half, 64, 0).unwrap();
    m.write(GAUGE + 16, Byte, 0xd0, 0).unwrap();
    m.write(GAUGE + 17, Byte, 0xd0, 0).unwrap();
    m.write(GAUGE + 32, Half, 64, 0).unwrap();
    m.write(GAUGE + 34, Half, 0, 0).unwrap();
    assert_eq!(m.deadline(), 256);
    policy(&mut m, 0, 127);
    let mut checkpoint = m.clone();
    m.advance(511);
    assert_eq!(m.motors()[0].updates, 0);
    policy(&mut m, 8, 511);
    assert_eq!(m.deadline(), 640);
    m.advance(640);
    assert_eq!(m.motors()[0].updates, 1);
    checkpoint.advance(640);
    assert_eq!(checkpoint.motors()[0].updates, 0)
}

#[test]
fn dma_mux_gates_the_request_line_independently_of_the_engine() {
    let mut m = Peripherals::new(Coverage::Strict);
    // A permanently high source is still subject to the mux gate.
    m.write(0xfffdc000, Byte, 0x80 | 56, 0).unwrap();
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    policy(&mut m, 8, 7);
    assert_eq!(m.peek(DMA + 52, Word), Some(1));
    policy(&mut m, 0, 15);
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
}

#[test]
fn a_late_clock_enable_cannot_receive_the_tail_of_a_frame() {
    fn queued() -> Peripherals {
        let mut m = Peripherals::new(Coverage::Strict);
        write(&mut m, CAN + 4, 0x01ba2043, 0);
        write(&mut m, CAN, 0x3003f, 0);
        write(&mut m, CAN + 128, 4 << 24, 0);
        m.enqueue(Can1, Node::Vehicle, Frame::new(42, &[10]).unwrap(), 0);
        write(&mut m, ME + 0x80, 8, 0);
        enter(&mut m, 0);
        m
    }
    // With a simultaneous enable and SOF, the controller is clocked.
    let mut m = queued();
    assert_eq!(m.advance(50000).traffic[0].outcome, Outcome::Received);
    m.enqueue(Can1, Node::Vehicle, Frame::new(42, &[11]).unwrap(), 50000);
    m.advance(50001);
    policy(&mut m, 0, 50007);
    policy(&mut m, 8, 50127);
    let traffic = m.advance(100000).traffic;
    assert_eq!(traffic[0].outcome, Outcome::Inactive);
    assert_eq!(m.peek(CAN + 136, Byte), Some(10));
    // A pulse while the transmitter is on the wire yields one failed
    // attempt, then re-arbitration with the original mailbox.
    write(&mut m, CAN + 144 + 4, 0x55 << 18, 100000);
    write(&mut m, CAN + 144, 12 << 24, 100000);
    m.advance(100001);
    policy(&mut m, 0, 100015);
    policy(&mut m, 8, 100255);
    let tick = m.advance(180000);
    assert_eq!(tick.traffic.len(), 2);
    assert_eq!(tick.traffic[0].outcome, Outcome::Inactive);
    assert_eq!(tick.traffic[1].outcome, Outcome::Sent);
    assert_eq!(tick.transmitted, [Frame::new(0x55, &[]).unwrap()]);
}

#[test]
fn staged_external_frame_before_enable_is_inactive_for_any_step_size() {
    let mut m = Peripherals::new(Coverage::Strict);
    write(&mut m, CAN + 4, 0x01ba2043, 0);
    write(&mut m, CAN, 0x3003f, 0);
    write(&mut m, CAN + 128, 4 << 24, 0);
    write(&mut m, ME + 0x80, 8, 0);
    enter(&mut m, 3);
    m.enqueue(Can1, Node::Vehicle, Frame::new(42, &[10]).unwrap(), 0);
    let mut stepped = m.clone();
    let complete = m.advance(50000).traffic;
    stepped.advance(1);
    stepped.advance(4);
    assert_eq!(complete, stepped.advance(50000).traffic);
    assert_eq!(complete[0].outcome, Outcome::Inactive);
}

#[test]
fn disabling_the_adc_clock_drops_timer_edges_without_replaying_them_on_enable() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 8);
    write(&mut m, PIT - 256, 0, 0);
    write(&mut m, PIT + 32, 9, 0);
    write(&mut m, PIT + 40, 1, 0);
    write(&mut m, ADC, 0, 0);
    write(&mut m, ADC + 0xa8, 1, 0);
    write(&mut m, ADC, (1 << 27) | (1 << 26), 0);
    m.write(PCTL + 32, Byte, 1, 23).unwrap();
    enter(&mut m, 23);
    m.advance(24);
    assert_eq!(m.peripheral_active(32), Some(false));
    // Timer edges at 40, 80 and 120 all precede the enable boundary.
    // Intentionally let the host advance cross the transition in one call.
    write(&mut m, ME + 0x84, 8, 123);
    enter(&mut m, 123);
    m.advance(124);
    assert_eq!(m.peripheral_active(32), Some(true));
    assert_eq!(m.peek(PIT + 44, Word), Some(1));
    assert_eq!(m.peek(ADC + 4, Word), Some(0));
    assert_eq!(m.deadline(), 160);
    m.advance(160);
    assert_eq!(m.peek(ADC + 4, Word), Some((1 << 24) | (32 << 9) | 4));
    m.advance(264);
    assert_eq!(m.peek(ADC + 0x180, Word), Some(1 << 19));
}
