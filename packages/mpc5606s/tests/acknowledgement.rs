//! Timed, synthetic FlexCAN peer loss. All stimuli are in memory.
use can::{Acknowledgement, Channel::*, Frame, Node, Outcome};
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};

const B: u32 = 0xfffc4000;
const ECR: u32 = B + 28;
const ESR: u32 = B + 32;
const FLAGS: u32 = B + 48;
const MB: u32 = B + 128;
const INTC: u32 = 0xfff48000;
const CTRL: u32 = 0x01ba2043;
const ACTIVE: u32 = 0x0023003f;
const BIT: u64 = 128;
fn frame() -> Frame {
    Frame::new(0x123, &[1, 2]).unwrap()
}
fn start() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    for v in [85, 86, 88] {
        m.write(INTC + 64 + v, Byte, 5, 0).unwrap()
    }
    m.set_peer_ack(Can1, false);
    for (a, v) in [
        (B, 0x50000000 | ACTIVE),
        (B + 4, CTRL),
        (B, ACTIVE),
        (MB + 4, 0x123 << 18),
        (MB + 8, 0x01020000),
        (MB, 0x0c020000),
    ] {
        m.write(a, Word, v, 0).unwrap()
    }
    m
}
fn first_end() -> u64 {
    1 + u64::from(frame().wire_bits() + 6) * BIT
}

#[test]
fn failed_attempt_has_exact_ack_slot_active_error_flag_and_retry() {
    let mut m = start();
    let ack = first_end() - 14 * BIT;
    let end = first_end();
    assert!(m.advance(ack - 1).traffic.is_empty());
    assert_eq!(m.peek(ECR, Word), Some(0));
    assert_eq!(m.peek(ESR, Word), Some(0x40));
    assert!(m.advance(ack).traffic.is_empty());
    assert_eq!(m.peek(ECR, Word), Some(8));
    assert_eq!(m.peek(ESR, Word), Some(0x2042));
    assert_eq!(m.peek(ESR, Word), Some(0x2042));
    assert_eq!(m.read(ESR, Word, ack).unwrap(), 0x2042);
    assert_eq!(m.read(ESR, Word, ack).unwrap(), 0x42);
    assert_eq!(m.peek(MB, Byte), Some(12));
    assert_eq!(m.interrupt(), None);
    m.write(B + 4, Word, CTRL | 0x4000, ack).unwrap();
    assert_eq!(m.interrupt(), Some(85));
    m.write(ESR + 3, Byte, 2, ack).unwrap();
    m.write(INTC + 24, Word, 0, ack).unwrap();
    assert_eq!(m.interrupt(), None);
    let tick = m.advance(end);
    assert!(tick.transmitted.is_empty());
    assert_eq!(tick.traffic.len(), 1);
    let e = tick.traffic[0];
    assert_eq!(
        (e.transfer.start, e.transfer.end, e.outcome),
        (1, end, Outcome::MissingAck)
    );
    assert_eq!(e.transfer.ack, Acknowledgement::MissingActive);
    let levels = e.transfer.wire_levels();
    assert_eq!(levels.len(), frame().wire_bits() as usize + 6);
    let tail = &levels[levels.len() - 16..];
    assert_eq!(tail[..2], [true; 2]);
    assert_eq!(tail[2..8], [false; 6]);
    assert_eq!(tail[8..], [true; 8]);
    assert_eq!(m.peek(FLAGS, Word), Some(0));
    assert_eq!(m.deadline(), end + 3 * BIT);
    let again = m.advance(2 * end + 3 * BIT - 1).traffic;
    assert_eq!(again[0].transfer.start, end + 3 * BIT);
    assert_eq!(again[0].transfer.frame, frame())
}

#[test]
fn passive_after_sixteen_attempts_without_bus_off_and_peer_can_rejoin() {
    let mut m = start();
    let period = first_end() - 1 + 3 * BIT;
    m.write(B + 4, Word, CTRL | 0x800, 0).unwrap();
    let tenth = first_end() + 10 * period;
    m.advance(tenth);
    assert_eq!(m.peek(ECR, Word), Some(88));
    assert_eq!(m.interrupt(), None);
    m.advance(tenth + period);
    assert_eq!(m.peek(ECR, Word), Some(96));
    assert_eq!(m.interrupt(), Some(86));
    m.write(ESR, Word, 1 << 17, tenth + period).unwrap();
    m.write(INTC + 24, Word, 0, tenth + period).unwrap();
    assert_eq!(m.interrupt(), None);
    let last_active = first_end() + 15 * period;
    m.advance(last_active);
    assert_eq!(m.peek(ECR, Word), Some(128));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x230, 0x210);
    let end = last_active + 25 * (period + 8 * BIT);
    let passive = m.advance(end);
    assert_eq!(passive.traffic.len(), 25);
    assert_eq!(passive.traffic[0].transfer.start, last_active + 11 * BIT);
    for e in passive.traffic {
        assert_eq!(e.transfer.ack, Acknowledgement::MissingPassive);
        let levels = e.transfer.wire_levels();
        assert!(levels[levels.len() - 16..].iter().all(|&v| v));
    }
    assert_eq!(m.peek(ECR, Word), Some(128));
    assert_eq!(m.can_stats(Can1).ack_errors, 41);
    assert_eq!(m.can_stats(Can1).transmitted, 0);
    assert_eq!(m.interrupt(), None);
    let mut disconnected = m.clone();
    m.set_peer_ack(Can1, true);
    let ok = m.advance(end + period * 2);
    assert_eq!(ok.transmitted, [frame()]);
    assert_eq!(ok.traffic[0].outcome, Outcome::Sent);
    assert_eq!(m.peek(ECR, Word), Some(127));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x30, 0);
    assert_eq!(m.peek(FLAGS, Word), Some(1));
    assert_eq!(m.peek(MB, Byte), Some(8));
    assert!(
        disconnected
            .advance(end + period * 2)
            .transmitted
            .is_empty()
    );
}

#[test]
fn an_external_source_can_use_the_passive_transmitters_suspend_interval() {
    let mut m = start();
    let end = first_end() + 15 * (first_end() - 1 + 3 * BIT);
    m.advance(end);
    let f = Frame::new(0x777, &[0]).unwrap();
    m.enqueue(Can1, Node::Vehicle, f, end);
    let next = m.advance(end + 2 * first_end() + 20 * BIT);
    assert_eq!(next.traffic[0].transfer.start, end + 3 * BIT);
    assert_eq!(next.traffic[0].transfer.frame, f);
    assert_eq!(next.traffic[0].transfer.ack, Acknowledgement::Dominant);
    assert_eq!(
        next.traffic[1].transfer.start,
        next.traffic[0].transfer.end + 3 * BIT
    )
}

#[test]
fn abort_blocks_retry_and_host_ack_survives_guest_reset() {
    let mut m = start();
    m.write(B, Word, ACTIVE | 0x1000, 0).unwrap();
    let end = first_end();
    m.advance(end);
    m.write(MB, Word, 9 << 24, end).unwrap();
    assert!(m.advance(end * 10).traffic.is_empty());
    assert_eq!(m.peek(FLAGS, Word), Some(1));
    assert_eq!(m.can_stats(Can1).ack_errors, 1);
    m.reset_at(ResetCause::Software, end * 10);
    assert!(!m.can_stats(Can1).peer_ack);
    assert!(m.can_stats(Can0).peer_ack);
    assert_eq!(m.peek(ECR, Word), Some(0));
    assert_eq!(m.peek(ESR, Word), Some(0))
}

#[test]
fn wrong_wire_rate_retries_with_controller_bit_time_and_loopback_ignores_external_ack() {
    let mut m = start();
    m.set_peer_ack(Can1, true);
    assert!(m.set_wire_rate(Can1, 250000));
    let failed = m.advance(first_end());
    assert_eq!(failed.traffic[0].outcome, Outcome::RateMismatch);
    assert_eq!(failed.traffic[0].transfer.rate, 500000);
    assert_eq!(m.peek(ECR, Word), Some(8));
    assert_eq!(m.can_stats(Can1).timing_errors, 1);
    assert!(m.set_wire_rate(Can1, 500000));
    assert_eq!(m.advance(first_end() * 3).transmitted, [frame()]);
    let mut m = start();
    m.write(B + 4, Word, CTRL | 0x1000, 0).unwrap();
    let x = m.advance(first_end() * 2);
    assert_eq!(x.traffic.len(), 1);
    assert_eq!(x.traffic[0].outcome, Outcome::Loopback);
    assert_eq!(m.can_stats(Can1).ack_errors, 0);
    assert!(x.transmitted.is_empty())
}

#[test]
fn freeze_permits_counter_setup_and_reading_a_peek_does_not_consume_an_error() {
    let mut m = start();
    m.write(ECR, Word, 0x8080, 0).unwrap();
    assert_eq!(m.peek(ECR, Word), Some(0));
    m.write(B, Word, 0x50000000 | ACTIVE, 0).unwrap();
    m.write(ECR, Word, 0x8060, 0).unwrap();
    assert_eq!(m.peek(ECR, Word), Some(0x8060));
    assert_eq!(m.peek(ESR, Word), Some(0x30310));
    m.write(B, Word, ACTIVE, 0).unwrap();
    m.receive(Frame::new(1, &[2]).unwrap(), 0);
    assert_eq!(m.peek(ECR, Word), Some(0x7f60));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x30, 0);
    m.write(B + 4, Word, CTRL | 8, 0).unwrap();
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x30, 0x10)
}
