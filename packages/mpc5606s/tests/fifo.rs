//! Six-entry legacy FlexCAN FIFO. No vehicle-specific identifiers.
use can::{Channel::Can1, Frame, Node, Outcome};
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals};

const CAN: u32 = 0xfffc4000;
const P: u32 = CAN + 0x80;
const TABLE: u32 = CAN + 0xe0;
const FLAGS: u32 = CAN + 0x30;
const INTC: u32 = 0xfff48000;
const CTRL: u32 = 0x01ba2043;
const FEN: u32 = 1 << 29;
const ACTIVE: u32 = 1 << 17 | 15;
fn setup(format: u32) -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 89, Byte, 5, 0).unwrap();
    m.write(CAN, Word, 0x50000000 | FEN | format << 8 | ACTIVE, 0)
        .unwrap();
    m.write(CAN + 4, Word, CTRL, 0).unwrap();
    m.write(CAN + 40, Word, 0xe0, 0).unwrap();
    for i in 0..8 {
        m.write(TABLE + i * 4, Word, u32::MAX, 0).unwrap()
    }
    m.write(CAN, Word, FEN | format << 8 | ACTIVE, 0).unwrap();
    m
}

#[test]
fn warning_and_loss_preserve_order_across_peeks_sticky_flags_and_clear() {
    let mut m = setup(0);
    m.write(TABLE, Word, 0x125 << 19, 0).unwrap();
    for n in 1..=7 {
        let f = Frame::new(0x125, &[n]).unwrap();
        assert_eq!(m.receive(f, n as u64 * 128), n <= 6);
        assert_eq!(
            m.peek(FLAGS, Word),
            Some(match n {
                1..=3 => 32,
                4..=6 => 96,
                _ => 224,
            })
        );
    }
    assert_eq!(m.can_stats(Can1).fifo_overflows, 1);
    assert_eq!(m.can_stats(Can1).received, 6);
    assert_eq!(m.interrupt(), Some(89));
    m.write(FLAGS + 3, Byte, 0xc0, 900).unwrap();
    for n in 1..=6 {
        assert_eq!(m.peek(P, Word), Some(0x10000 | n));
        assert_eq!(m.read(P, Word, 900).unwrap(), 0x10000 | n);
        assert_eq!(m.read(P + 8, Byte, 900).unwrap(), n);
        m.read(CAN + 8, Word, 900).unwrap();
        assert_eq!(m.read(P + 8, Byte, 900).unwrap(), n);
        m.write(FLAGS + 3, Byte, 32, 900).unwrap();
        m.write(INTC + 24, Word, 0, 900).unwrap();
        assert_eq!(m.interrupt(), if n == 6 { None } else { Some(89) });
    }
    assert_eq!(m.peek(FLAGS, Word), Some(0));
    assert!(m.receive(Frame::new(0x125, &[99]).unwrap(), 1024));
    assert_eq!(m.peek(P + 8, Byte), Some(99));
}

#[test]
fn idam_a_compares_format_rtr_and_all_identifier_bits() {
    let mut m = setup(0);
    m.write(TABLE, Word, 0xc0000000 | 0x1234567 << 1, 0)
        .unwrap();
    assert!(!m.receive(Frame::extended(0x1234567, &[]).unwrap(), 0));
    assert!(!m.receive(Frame::remote(0x1234566, true, 7).unwrap(), 0));
    assert!(m.receive(Frame::remote(0x1234567, true, 7).unwrap(), 0));
    assert_eq!(m.peek(P + 4, Word), Some(0x1234567));
    assert_eq!(m.peek(P, Word), Some(0x00770000))
}

#[test]
fn idam_b_and_c_compare_partial_identifiers_and_d_rejects_all() {
    let mut m = setup(1);
    let id = 0x1002345;
    m.write(TABLE, Word, 0x121 << 19 | 1 << 14 | (id >> 15), 0)
        .unwrap();
    assert!(m.receive(Frame::new(0x121, &[]).unwrap(), 0));
    assert!(!m.receive(Frame::new(0x122, &[]).unwrap(), 0));
    assert!(m.receive(Frame::extended(id ^ 0x7fff, &[]).unwrap(), 0));
    assert!(!m.receive(Frame::extended(id ^ 0x8000, &[]).unwrap(), 0));
    let mut m = setup(2);
    m.write(TABLE + 12, Word, 0x01234567, 0).unwrap();
    assert!(m.receive(Frame::new(0x23 << 3 | 7, &[]).unwrap(), 0));
    assert!(m.receive(Frame::remote(0x45 << 21 | 0x1fffff, true, 2).unwrap(), 0));
    assert!(!m.receive(Frame::extended(0x46 << 21, &[]).unwrap(), 0));
    let mut m = setup(3);
    m.write(CAN + 16, Word, 0, 0).unwrap();
    assert!(!m.receive(Frame::new(0, &[]).unwrap(), 0))
}

#[test]
fn legacy_and_individual_masks_apply_to_the_filter_table_not_the_mailbox_number() {
    let mut m = setup(0);
    m.write(TABLE + 24, Word, 0x340 << 19, 0).unwrap();
    let f = Frame::new(0x34f, &[]).unwrap();
    assert!(!m.receive(f, 0));
    m.write(CAN + 20, Word, 0xff80_0000, 0).unwrap();
    assert!(m.receive(f, 0));
    m.write(CAN, Word, FEN | ACTIVE | 1 << 16, 0).unwrap();
    for n in 0..8 {
        m.write(CAN + 0x880 + 4 * n, Word, u32::MAX, 0).unwrap()
    }
    assert!(!m.receive(f, 0));
    m.write(CAN + 0x880 + 4 * 6, Word, 0xff80_0000, 0).unwrap();
    assert!(m.receive(f, 0));
}

#[test]
fn full_fifo_uses_next_mailbox_then_syncs_timer_on_eight() {
    let mut m = setup(0);
    m.write(TABLE, Word, 0x255 << 19, 0).unwrap();
    m.write(CAN + 4, Word, CTRL | 32, 0).unwrap();
    let eight = P + 8 * 16;
    m.write(eight + 4, Word, 0x255 << 18, 0).unwrap();
    m.write(eight, Word, 4 << 24, 0).unwrap();
    for n in 1..=7 {
        assert!(m.receive(Frame::new(0x255, &[n]).unwrap(), n as u64 * 128))
    }
    assert_eq!(m.peek(FLAGS, Word), Some(1 << 8 | 0x60));
    assert_eq!(m.peek(eight + 8, Byte), Some(7));
    assert_eq!(m.peek(eight + 2, Half), Some(7));
    assert_eq!(m.peek_at(CAN + 8, Word, 896), Some(0));
    assert_eq!(m.can_stats(Can1).fifo_overflows, 0);
    m.write(CAN, Word, ACTIVE, 1000).unwrap();
    assert_eq!(m.peek(FLAGS, Word), Some(1 << 8));
    m.write(CAN, Word, ACTIVE | FEN, 1001).unwrap();
    assert!(m.receive(Frame::new(0x255, &[8]).unwrap(), 1002));
    assert_eq!(m.peek(P + 8, Byte), Some(8))
}

#[test]
fn remote_request_queues_a_real_contender_without_consulting_data_masks() {
    let mut m = setup(3);
    let slot = P + 8 * 16;
    m.write(slot + 4, Word, 0x123 << 18, 0).unwrap();
    m.write(slot + 8, Word, 0xabcdef00, 0).unwrap();
    m.write(slot, Word, 0x0a030000, 0).unwrap();
    m.write(CAN + 16, Word, 0, 0).unwrap();
    assert!(!m.receive(Frame::remote(0x124, false, 8).unwrap(), 0));
    m.enqueue(
        Can1,
        Node::Adapter,
        Frame::remote(0x123, false, 8).unwrap(),
        0,
    );
    let events = m.advance(100000).traffic;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].outcome, Outcome::ResponseQueued);
    assert_eq!(events[1].outcome, Outcome::Sent);
    assert_eq!(
        events[1].transfer.frame,
        Frame::new(0x123, &[0xab, 0xcd, 0xef]).unwrap()
    );
    assert_eq!(events[1].transfer.start, events[0].transfer.end + 384);
    assert_eq!(m.peek(slot, Byte), Some(10));
}

#[test]
fn successful_remote_transmission_arms_reception_and_a_fifo_match_suppresses_reply() {
    let mut m = setup(0);
    let slot = P + 8 * 16;
    m.write(slot + 4, Word, 0x132 << 18, 0).unwrap();
    m.write(slot, Word, 0x0c140000, 0).unwrap();
    let tick = m.advance(100000);
    assert_eq!(tick.transmitted, [Frame::remote(0x132, false, 4).unwrap()]);
    assert_eq!(m.peek(slot, Byte), Some(4));
    assert!(m.receive(Frame::new(0x132, &[1, 2]).unwrap(), 100001));
    assert_eq!(m.peek(slot + 8, Half), Some(258));
    m.write(slot, Word, 10 << 24, 100002).unwrap();
    m.write(TABLE, Word, 0x80000000 | 0x132 << 19, 100002)
        .unwrap();
    assert!(m.receive(Frame::remote(0x132, false, 8).unwrap(), 100003));
    assert!(m.advance(200000).traffic.is_empty());
    assert_eq!(m.peek(P, Word), Some(0x180000 | 781));
}
