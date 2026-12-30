use can::Frame;
use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};

#[test]
fn pit_priority_acknowledgement_and_deadline() {
    let mut m = Peripherals::new(Coverage::Strict);
    let pit = 0xc3ff0100;
    m.write(0xfff48040 + 59, Byte, 5, 0).unwrap();
    m.write(pit, Word, 9, 0).unwrap();
    m.write(pit + 8, Word, 3, 0).unwrap();
    assert_eq!(m.deadline(), 10);
    m.advance(9);
    assert_eq!(m.interrupt(), None);
    m.advance(10);
    assert_eq!(m.interrupt(), Some(59));
    assert_eq!(m.peek(pit + 12, Word), Some(1));
    m.write(pit + 12, Word, 1, 10).unwrap();
    assert_eq!(m.peek(pit + 12, Word), Some(0));
    m.write(0xfff48018, Word, 0, 10).unwrap();
    assert_eq!(m.peek(0xfff48008, Word), Some(0));
    assert_eq!(m.deadline(), 20);
}
#[test]
fn normal_telemetry_obeys_guest_mailbox_and_payload_length() {
    let mut m = Peripherals::new(Coverage::Strict);
    let base = 0xfffc4000;
    let slot = base + 128 + 16 * 41;
    let id = 42;
    m.write(slot + 4, Word, id << 18, 0).unwrap();
    m.write(slot, Word, 4 << 24, 0).unwrap();
    assert!(!m.receive(Frame::new(43, &[]).unwrap(), 100));
    let f = Frame::new(id as u16, &[1, 2, 3]).unwrap();
    assert!(m.receive(f, 128));
    assert!(!m.receive(f, 256));
    assert_eq!(m.peek(slot + 8, Word), Some(0x01020300));
    assert_eq!(m.peek(base + 44, Word), Some(1 << 9));
    m.write(base + 44, Word, 1 << 9, 260).unwrap();
    m.read(base + 10, Half, 260).unwrap();
    assert!(m.receive(f, 261));
}
#[test]
fn timed_transmit_completes_and_sets_flag() {
    let mut m = Peripherals::new(Coverage::Strict);
    let base = 0xfffc4000;
    let slot = base + 128 + 16 * 4;
    m.write(slot + 4, Word, 42 << 18, 0).unwrap();
    m.write(slot + 8, Word, 0x01020300, 0).unwrap();
    m.write(slot, Word, 0x0c030000, 0).unwrap();
    let due = m.deadline();
    assert!(m.advance(due - 1).transmitted.is_empty());
    assert_eq!(
        m.advance(due).transmitted,
        vec![Frame::new(42, &[1, 2, 3]).unwrap()]
    );
    assert_eq!(m.peek(base + 48, Word), Some(1 << 4));
}
#[test]
fn boundary_errors_are_returned_without_host_panics() {
    let mut m = Peripherals::new(Coverage::Strict);
    assert_eq!(
        m.read(u32::MAX, Word, 0).unwrap_err().kind,
        FaultKind::Unmapped
    );
    assert_eq!(m.peek(0xc3ffffff, Word), None);
    assert_eq!(
        m.read(0xc3fe0000, Word, 0).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
}
