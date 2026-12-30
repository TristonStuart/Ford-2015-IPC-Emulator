use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const SIUL: u32 = 0xc3f90000;
const WKPU: u32 = 0xc3f94000;
const INTC: u32 = 0xfff48000;
const SWT: u32 = 0xfff38000;

fn hardware(vector: u32) -> Peripherals {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + vector, Byte, 5, 0).unwrap();
    m
}
#[test]
fn parallel_masked_and_individual_views_share_one_output_latch() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(SIUL + 0xc00, Word, 0xc0000000, 0).unwrap();
    assert_eq!(m.peek(SIUL + 0x600, Half), Some(0x0101));
    assert!(!m.output_pin(0));
    m.write(SIUL + 0x40, Half, 0x0200, 0).unwrap();
    assert!(m.output_pin(0));
    m.write(SIUL + 0xc80, Word, 0xa0002000, 0).unwrap();
    assert_eq!(m.peek(SIUL + 0xc00, Word), Some(0x60000000));
    assert!(!m.output_pin(0));
    m.write(SIUL + 0x602, Byte, 0, 0).unwrap();
    assert_eq!(m.peek(SIUL + 0xc00, Word), Some(0x40000000));
}
#[test]
fn a_single_input_edge_latches_until_cleared_even_if_initially_masked() {
    let mut m = hardware(41);
    m.write(SIUL + 0x28, Word, 1, 0).unwrap();
    m.drive_pin(1, true);
    assert_eq!(m.peek(SIUL + 0xc40, Word), Some(0x40000000));
    assert_eq!(m.interrupt(), None);
    m.write(SIUL + 0x18, Word, 1, 0).unwrap();
    assert_eq!(m.interrupt(), Some(41));
    m.write(SIUL + 0x14, Word, 1, 0).unwrap();
    m.write(INTC + 24, Word, 0, 0).unwrap();
    m.drive_pin(1, true);
    m.drive_pin(1, false);
    assert_eq!(m.interrupt(), None);
    m.drive_pin(1, true);
    assert_eq!(m.interrupt(), Some(41));
}
#[test]
fn wake_and_interrupt_masks_are_independent() {
    let mut m = hardware(46);
    m.write(WKPU + 0x28, Word, 1, 0).unwrap();
    m.write(WKPU + 0x1c, Word, 1, 0).unwrap();
    m.drive_pin(0, true);
    assert!(m.wakeup_requested());
    assert_eq!(m.interrupt(), None);
    m.write(WKPU + 0x18, Word, 1, 0).unwrap();
    assert_eq!(m.interrupt(), Some(46));
    m.write(WKPU + 0x14, Word, 2, 0).unwrap();
    assert!(m.wakeup_requested());
    m.write(WKPU + 0x14, Word, 1, 0).unwrap();
    assert!(!m.wakeup_requested());
    m.drive_pin(0, true);
    assert!(!m.wakeup_requested());
}
#[test]
fn software_vectors_acknowledge_on_iack_read_and_restore_nested_priorities() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(INTC + 16, Word, 0x8000, 0).unwrap();
    m.write(INTC + 64, Word, 0x05050900, 0).unwrap();
    m.write(INTC + 33, Byte, 2, 0).unwrap();
    m.write(INTC + 32, Byte, 2, 0).unwrap();
    assert_eq!(m.interrupt(), None);
    m.write(INTC + 8, Word, 0, 0).unwrap();
    assert_eq!(m.interrupt(), Some(0));
    assert_eq!(m.peek(INTC + 16, Word), Some(0x8000));
    assert_eq!(m.peek(INTC + 8, Word), Some(0));
    assert_eq!(m.read(INTC + 16, Word, 0).unwrap(), 0x8000);
    assert_eq!(m.peek(INTC + 8, Word), Some(5));
    m.write(INTC + 32, Byte, 1, 0).unwrap();
    assert_eq!(m.interrupt(), None);
    m.write(INTC + 34, Byte, 2, 0).unwrap();
    assert_eq!(m.interrupt(), Some(2));
    assert_eq!(m.read(INTC + 16, Word, 0).unwrap(), 0x8008);
    assert_eq!(m.peek(INTC + 8, Word), Some(9));
    m.write(INTC + 34, Byte, 1, 0).unwrap();
    for priority in [5, 0] {
        m.write(INTC + 24, Word, 0, 0).unwrap();
        assert_eq!(m.peek(INTC + 8, Word), Some(priority));
    }
    assert_eq!(m.interrupt(), Some(1));
}
#[test]
fn watchdog_first_timeout_interrupts_and_second_consecutive_timeout_resets() {
    let mut m = hardware(28);
    for v in [0xc520, 0xd928] {
        m.write(SWT + 16, Word, v, 0).unwrap();
    }
    m.write(SWT + 8, Word, 256, 0).unwrap();
    m.write(SWT, Word, 0x80000149, 0).unwrap();
    m.advance(128000);
    assert_eq!(m.reset_requested, None);
    assert_eq!(m.interrupt(), Some(28));
    assert_eq!(m.peek(SWT + 4, Word), Some(1));
    m.write(SWT + 4, Word, 1, 128000).unwrap();
    m.write(INTC + 24, Word, 0, 128000).unwrap();
    assert_eq!(m.peek(SWT + 4, Word), Some(0));
    m.advance(255999);
    assert_eq!(m.reset_requested, None);
    m.advance(256000);
    assert_eq!(m.reset_requested, Some(ResetCause::WatchdogExpired));
}

#[test]
fn wire_edges_are_visible_to_wkpu_before_the_frame_finishes_with_flexcan_stopped() {
    use can::{Channel::*, Frame, Node, Outcome};
    let mut m = hardware(46);
    assert!(m.set_can_wake_pad(Can1, Some(26)));
    assert!(!m.set_can_wake_pad(Can1, Some(17)));
    assert!(m.set_wire_rate(Can1, 250_000));
    let bit = 256;
    let f = Frame::new(0x555, &[0x5a]).unwrap();
    m.write(WKPU + 0x2c, Word, 32, 0).unwrap();
    m.write(WKPU + 0x1c, Word, 32, 0).unwrap();
    m.enqueue(Can1, Node::Adapter, f, 0);
    assert!(m.advance(0).traffic.is_empty());
    assert!(!m.wakeup_requested());
    assert!(m.advance(1).traffic.is_empty());
    assert!(m.wakeup_requested());
    assert_eq!(m.interrupt(), None);
    // SOF (0), then first two identifier bits (10).
    m.write(WKPU + 0x28, Word, 32, 5).unwrap();
    m.write(WKPU + 0x14, Word, 32, 5).unwrap();
    assert_eq!(m.deadline(), 1 + bit);
    m.advance(bit);
    assert!(!m.wakeup_requested());
    m.advance(1 + bit);
    assert!(m.wakeup_requested());
    m.write(WKPU + 0x14, Word, 32, 1 + bit).unwrap();
    m.write(WKPU + 0x18, Word, 32, 1 + bit).unwrap();
    assert_eq!(m.deadline(), 1 + 2 * bit);
    m.advance(1 + 2 * bit);
    assert_eq!(m.interrupt(), Some(46));
    let event = m.advance(50000);
    assert_eq!(event.traffic.len(), 1);
    assert_eq!(event.traffic[0].outcome, Outcome::Inactive);
}
#[test]
fn wakeup_wiring_survives_reset_without_coupling_the_two_buses() {
    use can::{Channel::*, Frame, Node};
    let mut m = hardware(48);
    assert!(m.set_can_wake_pad(Can0, Some(109)));
    m.functional_reset();
    m.write(WKPU + 0x2c, Word, 1 << 17, 0).unwrap();
    m.write(WKPU + 0x1c, Word, 1 << 17, 0).unwrap();
    let f = Frame::new(0x242, &[]).unwrap();
    m.enqueue(Can1, Node::Vehicle, f, 0);
    m.advance(1);
    assert!(!m.wakeup_requested());
    m.enqueue(Can0, Node::Recorded, f, 1);
    m.advance(2);
    assert!(m.wakeup_requested());
    m.write(WKPU + 0x2c, Word, 0, 2).unwrap();
    m.write(WKPU + 0x14, Word, 1 << 17, 2).unwrap();
    m.advance(30000);
    assert!(!m.wakeup_requested());
}
