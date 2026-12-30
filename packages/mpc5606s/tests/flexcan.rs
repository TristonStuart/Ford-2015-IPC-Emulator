//! Peripheral tests use synthetic CAN data, with reset FIRC at 16 MHz.
use can::{Channel::*, Frame, Node, Outcome};
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const A: u32 = 0xfffc0000;
const B: u32 = 0xfffc4000;
const INTC: u32 = 0xfff48000;
const CGM: u32 = 0xc3fe0000;
const CTRL: u32 = 0x01ba2043;
const ACTIVE: u32 = 0x0003003f;
fn slot(base: u32, n: u32) -> u32 {
    base + 128 + n * 16
}
fn write(m: &mut Peripherals, a: u32, value: u32, at: u64) {
    m.write(a, Word, value, at).unwrap();
}
fn setup() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    write(&mut m, INTC, 1, 0);
    write(&mut m, INTC + 8, 0, 0);
    for base in [A, B] {
        write(&mut m, base, 0x5003003f, 0);
        write(&mut m, base + 4, CTRL, 0);
        write(&mut m, base, ACTIVE, 0);
    }
    m
}
fn rx(m: &mut Peripherals, b: u32, i: u32, id: u32, mask: u32) {
    write(m, b + 0x880 + i * 4, mask << 18, 0);
    write(m, slot(b, i) + 4, id << 18, 0);
    write(m, slot(b, i), 4 << 24, 0);
}
fn send(m: &mut Peripherals, b: u32, i: u32, id: u32, now: u64) {
    write(m, slot(b, i) + 4, id << 18, now);
    write(m, slot(b, i), 12 << 24, now);
}
#[test]
fn two_banks_have_independent_masks_timers_and_transmit_lines() {
    let mut m = setup();
    rx(&mut m, A, 2, 0x123, 0x7ff);
    rx(&mut m, B, 2, 0x124, 0x7ff);
    let f = Frame::new(0x123, &[9]).unwrap();
    assert!(!m.receive_on(Can1, f, 0));
    assert!(m.receive_on(Can0, f, 0));
    assert_eq!(m.peek(A + 48, Word), Some(4));
    assert_eq!(m.peek(B + 48, Word), Some(0));
    write(&mut m, A + 8, 0xf000, 0);
    assert_eq!(m.peek_at(A + 8, Word, 128), Some(0xf001));
    assert_eq!(m.peek_at(B + 8, Word, 128), Some(1));
    send(&mut m, A, 9, 5, 128);
    send(&mut m, B, 9, 6, 128);
    let events = m.advance(30000).traffic;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].transfer.start, events[1].transfer.start);
    assert_ne!(events[0].channel, events[1].channel);
    assert_eq!(m.can_stats(Can0).transmitted, 1);
    assert_eq!(m.can_stats(Can1).transmitted, 1);
}
#[test]
fn all_interrupt_groups_and_mask_byte_lanes_follow_their_sources() {
    for (base, ch, first) in [(A, Can0, 68), (B, Can1, 88)] {
        let mut m = setup();
        for (g, n) in [3, 7, 9, 14, 31, 63].into_iter().enumerate() {
            let v = first + g as u32;
            m.write(INTC + 64 + v, Byte, 4, 0).unwrap();
            rx(&mut m, base, n, 100 + n, 0x7ff);
            assert!(m.receive_on(ch, Frame::new(100 + n as u16, &[]).unwrap(), 0));
            assert_eq!(m.interrupt(), None);
            let flags = base + if n < 32 { 48 } else { 44 } + 3 - (n % 32) / 8;
            m.write(flags - 8, Byte, 1 << (n % 8), 0).unwrap();
            assert_eq!(m.interrupt(), Some(v as u16));
            m.write(flags, Byte, 1 << (n % 8), 0).unwrap();
            write(&mut m, INTC + 24, 0, 0);
            assert_eq!(m.interrupt(), None);
        }
    }
}
#[test]
fn individual_queue_overruns_last_matching_buffer_when_no_free_one_remains() {
    let mut m = setup();
    for i in [3, 4] {
        rx(&mut m, B, i, 0x100, 0x7f0);
    }
    for n in 0..3 {
        assert!(m.receive(Frame::new(0x101 + n, &[n as u8]).unwrap(), 0));
    }
    assert_eq!(m.peek(slot(B, 3) + 8, Byte), Some(0));
    assert_eq!(m.peek(slot(B, 4) + 8, Byte), Some(2));
    assert_eq!(m.peek(slot(B, 4), Byte), Some(6));
    assert_eq!(m.can_stats(Can1).overruns, 1);
    assert!(!m.receive(Frame::new(0x110, &[]).unwrap(), 0));
}
#[test]
fn lock_and_unlock_are_separate_from_w1c_and_passive_observation() {
    let mut m = setup();
    rx(&mut m, B, 11, 22, 0x7ff);
    let p = slot(B, 11);
    let frame = |v| Frame::new(22, &[v]).unwrap();
    assert!(m.receive(frame(1), 0));
    m.read(p, Half, 0).unwrap();
    write(&mut m, B + 48, 1 << 11, 0);
    assert!(m.receive(frame(2), 0));
    assert_eq!(m.peek_at(B + 8, Word, 128), Some(1));
    assert_eq!(m.peek(p + 8, Byte), Some(1));
    m.read(B + 10, Half, 128).unwrap();
    assert_eq!(m.peek(p + 8, Byte), Some(2));
    assert_eq!(m.peek(B + 48, Word), Some(1 << 11));
    m.read(p, Word, 128).unwrap();
    assert!(m.receive(frame(3), 128));
    m.read(p + 16, Word, 128).unwrap();
    assert_eq!(m.peek(p + 8, Byte), Some(3));
}
#[test]
fn legacy_mask_sixteen_mailbox_limit_and_individual_filters_are_distinct() {
    let mut m = setup();
    write(&mut m, B, 15, 0);
    rx(&mut m, B, 16, 10, 0x7ff);
    rx(&mut m, B, 14, 0x310, 0);
    assert!(!m.receive(Frame::new(10, &[]).unwrap(), 0));
    assert!(!m.receive(Frame::new(0x311, &[]).unwrap(), 0));
    write(&mut m, B + 20, 0x7f0 << 18, 0);
    assert!(m.receive(Frame::new(0x311, &[]).unwrap(), 0));
}
#[test]
fn soft_reset_preserves_ctrl_and_mailbox_data_but_clears_events() {
    let mut m = setup();
    rx(&mut m, B, 2, 7, 0x7ff);
    assert!(m.receive(Frame::new(7, &[9]).unwrap(), 0));
    m.write(B, Half, 0x200, 128).unwrap();
    assert_eq!(m.peek(B + 4, Word), Some(CTRL));
    assert_eq!(m.peek(B + 48, Word), Some(0));
    assert_eq!(m.peek(slot(B, 2) + 8, Byte), Some(9));
    assert_eq!(m.peek(B + 0x888, Word), Some(0x1ffc0000));
    assert_eq!(m.peek_at(B + 8, Word, 4096), Some(0));
    assert_eq!(m.can_stats(Can1).rate, 0);
    assert!(!m.receive(Frame::new(7, &[]).unwrap(), 4096));
    // FIFO requires at least eight slots. An undersized MAXMB is inactive.
    m.write(B, Word, 1 << 29, 4096).unwrap();
    assert!(!m.receive(Frame::new(7, &[]).unwrap(), 4096));
}
#[test]
fn clock_selection_prescale_freeze_and_link_rate_are_independent() {
    let mut m = setup();
    assert_eq!(m.can_stats(Can0).rate, 500000);
    write(&mut m, A, 0x5003003f, 128);
    assert_eq!(m.peek_at(A + 8, Word, 4096), Some(1));
    assert_eq!(m.peek_at(B + 8, Word, 4096), Some(32));
    m.write(CGM + 0x37d, Byte, 0x83, 4096).unwrap();
    assert_eq!(m.can_stats(Can1).rate, 125000);
    write(&mut m, A, ACTIVE, 4096);
    assert_eq!(m.can_stats(Can0).rate, 125000);
    assert!(m.set_wire_rate(Can0, 125000));
    assert!(!m.set_wire_rate(Can0, 0));
    let f = Frame::new(10, &[]).unwrap();
    for bus in [Can0, Can1] {
        m.enqueue(bus, Node::Vehicle, f, 4096);
    }
    let events = m.advance(64000).traffic;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].outcome, Outcome::RateMismatch);
    assert_eq!(events[1].outcome, Outcome::Unmatched);
    m.reset_at(ResetCause::Software, 64000);
    assert_eq!(m.can_stats(Can0).wire_rate, 125000);
}
#[test]
fn winning_id_completes_first_then_intermission_then_the_next_mailbox() {
    let mut m = setup();
    send(&mut m, A, 4, 0x222, 0);
    send(&mut m, A, 6, 0x111, 0);
    let traffic = m.advance(32000).traffic;
    assert_eq!(traffic.len(), 2);
    assert_eq!((traffic[0].mailbox, traffic[1].mailbox), (Some(6), Some(4)));
    assert_eq!(traffic[1].transfer.start - traffic[0].transfer.end, 3 * 128);
    assert_eq!(m.peek(A + 48, Word), Some((1 << 4) | (1 << 6)));
}

#[test]
fn transmitted_extended_frame_and_received_standard_frame_share_a_wire() {
    let mut m = setup();
    let incoming = Frame::new(10, &[0xa5]).unwrap();
    rx(&mut m, B, 0, 10, 0x7ff);
    m.enqueue(Can1, Node::Adapter, incoming, 0);
    let p = slot(B, 1);
    write(&mut m, p + 4, 10 << 18 | 0xf13, 0);
    write(&mut m, p + 8, 0x08070000, 0);
    write(&mut m, p, 0x0c620000, 0);
    let end = 1 + 128 * u64::from(incoming.wire_bits());
    assert!(m.advance(end - 1).traffic.is_empty());
    assert_eq!(m.peek(B + 48, Word), Some(0));
    let received = m.advance(end).traffic;
    assert_eq!(
        (received[0].outcome, received[0].mailbox),
        (Outcome::Received, Some(0))
    );
    let sent = m.advance(end + 100000).traffic;
    assert_eq!(
        sent[0].transfer.frame,
        Frame::extended(10 << 18 | 0xf13, &[8, 7]).unwrap()
    );
    assert_eq!(sent[0].outcome, Outcome::Sent);
    assert_eq!(sent[0].transfer.start, end + 384);
}
#[test]
fn listen_only_cannot_transmit_and_loopback_has_no_external_tx() {
    let mut m = setup();
    rx(&mut m, B, 1, 0x172, 0x7ff);
    write(&mut m, B + 4, CTRL | 8, 0);
    send(&mut m, B, 3, 0x172, 0);
    assert!(m.advance(100000).traffic.is_empty());
    write(&mut m, B + 4, CTRL | 0x1000, 100000);
    let tick = m.advance(200000);
    assert_eq!(tick.traffic[0].outcome, Outcome::Loopback);
    assert!(tick.transmitted.is_empty());
    assert_eq!(m.peek(B + 48, Word), Some(10));
}
#[test]
fn timer_wraps_and_timestamp_sync_on_buffer_zero_restores_zero() {
    let mut m = setup();
    write(&mut m, A + 8, 65535, 0);
    assert_eq!(m.read(A + 10, Half, 128).unwrap(), 0);
    rx(&mut m, B, 0, 123, 0x7ff);
    write(&mut m, B + 4, CTRL | 32, 0);
    assert!(m.receive(Frame::new(123, &[]).unwrap(), 512));
    assert_eq!(m.peek(slot(B, 0) + 2, Half), Some(4));
    assert_eq!(m.peek_at(B + 8, Word, 512), Some(0));
}

#[test]
fn leaving_freeze_after_sof_does_not_store_the_frame_in_progress() {
    let mut m = setup();
    write(&mut m, B, ACTIVE | 0x50000000, 0);
    rx(&mut m, B, 3, 0x111, 0x7ff);
    let f = Frame::new(0x111, &[1, 2, 3]).unwrap();
    m.enqueue(Can1, Node::Vehicle, f, 0);
    m.advance(1);
    write(&mut m, B, ACTIVE, 4096);
    let first = m.advance(20000);
    assert_eq!(first.traffic.len(), 1);
    assert_eq!(first.traffic[0].outcome, Outcome::Inactive);
    assert_eq!(m.peek(B + 48, Word), Some(0));
    m.enqueue(Can1, Node::Vehicle, f, 20000);
    let second = m.advance(40000);
    assert_eq!(second.traffic[0].outcome, Outcome::Received);
    assert_eq!(m.peek(B + 48, Word), Some(8))
}
