use can::Frame;
use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};

#[test]
fn pit_priority_acknowledgement_and_deadline() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    let pit = 0xc3ff0100;
    m.write(0xfff48000, Word, 1, 0).unwrap();
    m.write(0xfff48008, Word, 0, 0).unwrap();
    m.write(0xfff48040 + 59, Byte, 5, 0).unwrap();
    m.write(0xc3ff0000, Word, 0, 0).unwrap();
    m.write(pit, Word, 9, 0).unwrap();
    m.write(pit + 8, Word, 3, 0).unwrap();
    // In DRUN, ten 16 MHz system cycles take forty 64 MHz reference ticks.
    assert_eq!(m.deadline(), 40);
    m.advance(39);
    assert_eq!(m.interrupt(), None);
    m.advance(40);
    assert_eq!(m.interrupt(), Some(59));
    assert_eq!(m.peek(pit + 12, Word), Some(1));
    m.write(pit + 12, Word, 1, 40).unwrap();
    assert_eq!(m.peek(pit + 12, Word), Some(0));
    m.write(0xfff48018, Word, 0, 40).unwrap();
    assert_eq!(m.peek(0xfff48008, Word), Some(0));
    assert_eq!(m.deadline(), 80);
}
#[test]
fn normal_telemetry_obeys_guest_mailbox_and_payload_length() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    let base = 0xfffc4000;
    m.write(base + 4, Word, 0x01ba2043, 0).unwrap();
    m.write(base, Word, 0x3003f, 0).unwrap();
    let slot = base + 128 + 16 * 41;
    m.write(base + 0x880 + 4 * 41, Word, 0x1ffc0000, 0).unwrap();
    let id = 42;
    m.write(slot + 4, Word, id << 18, 0).unwrap();
    m.write(slot, Word, 4 << 24, 0).unwrap();
    assert!(!m.receive(Frame::new(43, &[]).unwrap(), 100));
    let f = Frame::new(id as u16, &[1, 2, 3]).unwrap();
    assert!(m.receive(f, 128));
    m.read(slot, Word, 128).unwrap();
    assert!(m.receive(f, 256));
    assert_eq!(m.peek(slot + 8, Word), Some(0x01020300));
    assert_eq!(m.peek(base + 44, Word), Some(1 << 9));
    m.write(base + 44, Word, 1 << 9, 260).unwrap();
    m.read(base + 10, Half, 260).unwrap();
    assert!(m.receive(f, 261));
}
#[test]
fn timed_transmit_completes_and_sets_flag() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    let base = 0xfffc4000;
    m.write(base + 4, Word, 0x01ba2043, 0).unwrap();
    m.write(base, Word, 0x3003f, 0).unwrap();
    let slot = base + 128 + 16 * 4;
    m.write(slot + 4, Word, 42 << 18, 0).unwrap();
    m.write(slot + 8, Word, 0x01020300, 0).unwrap();
    m.write(slot, Word, 0x0c030000, 0).unwrap();
    let start = m.deadline();
    assert!(m.advance(start).transmitted.is_empty());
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
        m.read(0xc3fe0020, Word, 0).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
}

#[test]
fn pit_waits_for_the_module_clock_and_reasserts_uncleared_flags() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    let pit = 0xc3ff0100;
    let mcr = pit - 256;
    m.write(0xfff48000, Word, 1, 0).unwrap();
    m.write(0xfff48008, Word, 0, 0).unwrap();
    m.write(0xfff48040 + 59, Byte, 5, 0).unwrap();
    m.write(pit, Word, 9, 0).unwrap();
    m.write(pit + 8, Word, 1, 0).unwrap();
    assert_eq!(m.deadline(), u64::MAX);
    m.advance(400);
    assert_eq!(m.peek(pit + 12, Word), Some(0));
    m.write(mcr, Word, 0, 400).unwrap();
    assert_eq!(m.deadline(), 440);
    m.write(mcr, Word, 2, 420).unwrap();
    assert_eq!(m.read(pit + 4, Word, 600).unwrap(), 4);
    m.write(mcr, Word, 0, 600).unwrap();
    assert_eq!(m.deadline(), 620);
    m.advance(620);
    assert_eq!(m.interrupt(), None);
    m.write(pit + 8, Word, 3, 620).unwrap();
    for _ in 0..2 {
        assert_eq!(m.interrupt(), Some(59));
        m.write(0xfff48018, Word, 0, 620).unwrap();
    }
    m.write(pit + 12, Word, 1, 620).unwrap();
    assert_eq!(m.interrupt(), None);
}

#[test]
fn processor_port_reads_and_register_mirror_agree_on_wait_state_changes() {
    let mut m = Peripherals::new(Coverage::Strict);
    assert_eq!(m.flash_read_config(), [0x108593ed, 0x10858181]);
    m.write(0xc3f8801c, Word, 0x108393ed, 0).unwrap();
    assert_eq!(m.read(0xffe8801c, Word, 0).unwrap(), 0x108393ed);
    assert_eq!(m.peek(0xffe8801c, Word), Some(0x108393ed));
    m.write(0xffe88020, Word, 0xffffffff, 1).unwrap();
    assert_eq!(m.read(0xc3f88020, Word, 1).unwrap(), 0xffff8181);
    assert_eq!(
        m.write(0xffe88020, Half, 0, 2).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
}
