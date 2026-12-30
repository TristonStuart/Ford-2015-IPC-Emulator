use can::{Channel, Frame, Node};
use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};
const RTC: u32 = 0xc3fec000;
const LCD: u32 = 0xffe74000;
const SAMPLE: u32 = 0xffe70000;
const LIN: u32 = 0xffe40000;
const INTC: u32 = 0xfff48000;
fn board(vector: u32) -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + vector, Byte, 4, 0).unwrap();
    m
}
#[test]
fn autonomous_interrupt_synchronizes_on_first_match_and_rolls_at_programmed_period() {
    let mut m = board(39);
    assert_eq!(m.peek(RTC, Word), Some(0x80000000));
    m.write(RTC + 4, Word, 0x8000e004, 0).unwrap();
    assert_eq!(m.deadline(), 28);
    m.advance(27);
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.peek_at(RTC + 12, Word, 27), Some(6));
    m.advance(28);
    assert_eq!(m.interrupt(), Some(39));
    assert_eq!(m.deadline(), 48);
    m.write(RTC + 8, Word, 0x2000, 28).unwrap();
    m.write(INTC + 24, Word, 0, 28).unwrap();
    assert_eq!(m.interrupt(), None);
    m.advance(48);
    assert_eq!(m.interrupt(), Some(39));
    m.write(RTC + 4, Word, 0, 49).unwrap();
    assert_eq!(m.peek_at(RTC + 12, Word, 100), Some(0));
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn rtc_compare_and_rollover_status_have_independent_clears() {
    let mut m = board(38);
    m.write(RTC + 4, Word, 0xd0012000, 0).unwrap();
    assert_eq!(m.deadline(), 4096);
    m.advance(4096);
    assert_eq!(m.interrupt(), Some(38));
    assert_eq!(m.read(RTC + 12, Word, 4096).unwrap(), 1024);
    let wrap = 1u64 << 34;
    m.advance(wrap);
    assert_eq!(m.peek(RTC + 8, Word), Some(0x20000400));
    assert_eq!(m.read(RTC + 12, Word, wrap).unwrap(), 0);
    m.write(RTC + 8, Word, 0x20000000, wrap).unwrap();
    assert_eq!(m.peek(RTC + 8, Word), Some(0x400));
}
#[test]
fn segment_driver_uses_separate_frame_timing_and_never_activates_dcu() {
    let mut m = board(199);
    m.write(LCD + 32, Word, u32::MAX, 0).unwrap();
    assert_eq!(m.peek(LCD + 32, Word), Some(0x3f3f3f3f));
    m.write(LCD + 4, Word, 1 << 24, 0).unwrap();
    m.write(LCD, Word, 0x80020100, 0).unwrap();
    let eof = 4 * 2 * 480 * 2;
    assert_eq!(m.deadline(), eof);
    assert!(!m.advance(eof).frame_due);
    assert_eq!(m.interrupt(), Some(199));
    m.write(LCD, Word, 1 << 16, eof).unwrap();
    assert_eq!(m.peek(LCD, Word), Some(0));
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn sampler_records_stuffed_sof_and_identifier_with_can_controller_asleep() {
    let mut m = board(0);
    let f = Frame::new(0x123, &[0; 8]).unwrap();
    let levels = f.wire_levels();
    assert_eq!(levels.len(), usize::from(f.wire_bits()));
    assert_eq!(&levels[..4], &[false, false, false, true]);
    m.write(SAMPLE, Word, 0x247, 0).unwrap();
    m.enqueue(Channel::Can1, Node::Vehicle, f, 0);
    m.advance(1);
    assert_ne!(m.peek(SAMPLE, Word).unwrap() & 0x4000, 0);
    let end = 1 + 384 * 16;
    m.advance(end - 1);
    assert_eq!(m.peek(SAMPLE, Word).unwrap() & 0x8000, 0);
    m.advance(end);
    assert_ne!(m.peek(SAMPLE, Word).unwrap() & 0x8000, 0);
    m.write(SAMPLE, Word, 0, end).unwrap();
    assert_eq!(m.read(SAMPLE + 4, Word, end).unwrap(), 0xff);
    for i in 0..12u32 {
        let mut word = 0;
        for j in 0..4 {
            word = (word << 8) | if levels[i as usize * 4 + j] { 255 } else { 0 };
        }
        assert_eq!(m.peek(SAMPLE + 4 + 4 * i, Word), Some(word));
    }
}
#[test]
fn sampler_skips_one_frame_and_ignores_the_unselected_wire() {
    let mut m = board(0);
    let f = Frame::new(0x123, &[0; 8]).unwrap();
    m.write(SAMPLE, Word, 7, 0).unwrap();
    for bus in [Channel::Can1, Channel::Can0] {
        m.enqueue(bus, Node::Vehicle, f, 0);
    }
    m.advance(20000);
    assert_eq!(m.peek(SAMPLE, Word).unwrap() & 0xc000, 0);
    m.enqueue(Channel::Can0, Node::Vehicle, f, 20000);
    m.advance(30000);
    assert_eq!(m.peek(SAMPLE, Word).unwrap() & 0xc000, 0x8000);
}
#[test]
fn linflex_uses_the_active_mode_fractional_clock_and_filter() {
    let mut m = board(79);
    assert_eq!(m.peek(LIN, Word), Some(0x82));
    assert!(!m.receive_lin(0x12, &[1, 2]));
    m.write(LIN + 2, Half, 0x81, 0).unwrap();
    assert_eq!(m.peek(LIN + 8, Word).unwrap() >> 12, 1);
    m.write(LIN + 36, Word, 4, 0).unwrap();
    m.write(LIN + 40, Word, 10, 0).unwrap();
    assert_eq!(m.lin_baud(0), Some(16_000_000 / 164));
    m.write(LIN + 64, Word, 1, 0).unwrap();
    m.write(LIN + 76, Word, 0x412, 0).unwrap();
    m.write(LIN + 4, Word, 4, 0).unwrap();
    m.write(LIN + 2, Half, 0x80, 0).unwrap();
    assert!(!m.receive_lin(0x13, &[1, 2]));
    assert!(m.receive_lin(0x12, &[1, 2]));
    assert_eq!(m.interrupt(), Some(79));
    assert_eq!(m.peek(LIN + 56, Word), Some(0x0201));
    assert_eq!(m.peek(LIN + 68, Word), Some(1));
    m.write(LIN + 10, Half, 0x204, 0).unwrap();
    assert_eq!(m.peek(LIN + 8, Word).unwrap() & 0x204, 0);
    assert_eq!(
        m.read(LIN + 0x4040, Word, 0).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
}
