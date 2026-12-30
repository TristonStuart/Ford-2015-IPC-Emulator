//! Offline FlexCAN fault confinement, using only synthetic frames.
use can::{Acknowledgement, Channel::*, Frame, Node, Outcome};
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const B: u32 = 0xfffc4000;
const CTRL: u32 = B + 4;
const ECR: u32 = B + 28;
const ESR: u32 = B + 32;
const FLAGS: u32 = B + 48;
const MB: u32 = B + 128;
const RUN: u32 = 0x0023003f;
const TIMING: u32 = 0x01ba2003 | (1 << 15);
const MANUAL: u32 = 64;
const BIT: u64 = 128;
const GROUP: u64 = 11 * BIT;
const FULL: u64 = 128 * GROUP;
fn frame() -> Frame {
    Frame::new(0x123, &[1, 2]).unwrap()
}
fn start(manual: bool) -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.set_tx_fault(Can1, true);
    let intc = 0xfff48000;
    for (a, v) in [
        (intc, 1),
        (intc + 8, 0),
        (B, 0x50000000 | RUN),
        (CTRL, TIMING | if manual { MANUAL } else { 0 }),
        (B, RUN),
        (MB + 4, 0x123 << 18),
        (MB + 8, 0x01020000),
        (MB, 0x0c020000),
    ] {
        m.write(a, Word, v, 0).unwrap();
    }
    m.write(intc + 64 + 86, Byte, 5, 0).unwrap();
    m
}
fn fault_tick() -> u64 {
    // 15 active starts before the threshold, then sixteen additional
    // intermission extensions, including the one after attempt 16.
    let prefix = u64::from(frame().control_sample());
    1 + (31 * (prefix + 14 + 3) + 16 * 8 + prefix) * BIT
}
fn disconnected(manual: bool) -> (Peripherals, u64) {
    let mut m = start(manual);
    let t = fault_tick();
    m.advance(t);
    assert!(m.can_stats(Can1).bus_off);
    m.set_tx_fault(Can1, false);
    (m, t)
}
#[test]
fn bit_errors_advance_past_passive_and_bus_off_latches_at_the_sample_not_eof() {
    let mut m = start(false);
    let t = fault_tick();
    let first = m.advance(t - 1);
    assert_eq!(first.traffic.len(), 31);
    assert!(first.transmitted.is_empty());
    for (i, row) in first.traffic.iter().enumerate() {
        assert_eq!(row.outcome, Outcome::BitError);
        let tx = row.transfer;
        assert_eq!(
            tx.ack,
            Acknowledgement::ControlBitError { passive: i >= 16 }
        );
        let levels = tx.wire_levels();
        assert_eq!(tx.end - tx.start, levels.len() as u64 * BIT);
        assert_eq!(tx.error_time(64_000_000), Some(tx.end - 14 * BIT));
        assert_eq!(&levels[levels.len() - 14..levels.len() - 8], &[i >= 16; 6]);
        assert!(levels[levels.len() - 8..].iter().all(|x| *x));
    }
    assert_eq!(m.peek(ECR, Word), Some(248));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x30, 16);
    assert_eq!(m.interrupt(), None);
    assert!(m.advance(t).traffic.is_empty());
    assert_eq!(m.peek(FLAGS, Word), Some(0));
    assert_eq!(m.peek(ECR, Word), Some(0));
    assert_eq!(m.read(ESR, Word, t).unwrap() & 0xfc36, 0x4026);
    assert_eq!(m.read(ESR, Word, t).unwrap() & 0xfc36, 0x26);
    assert_eq!(m.interrupt(), Some(86));
    m.write(ESR, Word, 4, t).unwrap();
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x36, 0x22);
    let stats = m.can_stats(Can1);
    assert_eq!(
        (
            stats.history.entries,
            stats.history.bit_errors,
            stats.ack_errors
        ),
        (1, 32, 0)
    );
    assert!(!m.can_stats(Can0).bus_off);
    let last = m.advance(t + 14 * BIT);
    assert_eq!(last.traffic.len(), 1);
    assert_eq!(last.traffic[0].outcome, Outcome::BitError);
    assert!(last.transmitted.is_empty());
}

#[test]
fn automatic_recovery_observes_128_complete_groups_and_retries_the_unfinished_mailbox() {
    let (mut m, t) = disconnected(false);
    m.advance(t + GROUP - 1);
    assert_eq!(m.peek(ECR, Word), Some(0));
    m.advance(t + GROUP);
    assert_eq!(m.peek(ECR, Word), Some(1));
    m.write(CTRL, Word, TIMING | MANUAL, t + GROUP).unwrap();
    let mut copy = m.clone();
    assert!(m.advance(t + FULL - 1).transmitted.is_empty());
    assert_eq!(m.peek(ECR, Word), Some(127));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x230, 0x20);
    assert_eq!(m.peek(FLAGS, Word), Some(0));
    m.advance(t + FULL);
    assert_eq!(m.peek(ECR, Word), Some(0));
    assert_eq!(m.peek(ESR, Word).unwrap() & 0x34, 4);
    assert_eq!(m.can_stats(Can1).history.recovered, 1);
    let end = t + FULL + 1 + u64::from(frame().wire_bits()) * BIT;
    assert!(m.advance(end - 1).transmitted.is_empty());
    let events = m.advance(end);
    assert_eq!(events.transmitted, [frame()]);
    assert_eq!(m.peek(FLAGS, Word), Some(1));
    let replay = copy.advance(end);
    assert_eq!(replay.traffic.last(), events.traffic.last());
    assert_eq!(copy.peek(ESR, Word), m.peek(ESR, Word));
}

#[test]
fn late_manual_release_requires_an_additional_idle_sequence_and_early_release_does_not() {
    let (mut m, t) = disconnected(true);
    let mut early = m.clone();
    early.write(CTRL, Word, TIMING, t).unwrap();
    early.write(CTRL, Word, TIMING | MANUAL, t + 1).unwrap();
    early.advance(t + FULL);
    assert!(!early.can_stats(Can1).bus_off);
    let now = t + 3 * FULL;
    assert!(m.advance(now).transmitted.is_empty());
    assert_eq!(m.peek(ECR, Word), Some(128));
    assert!(m.can_stats(Can1).bus_off);
    assert_eq!(m.can_stats(Can1).recovery_sequences, 128);
    m.write(CTRL, Word, TIMING, now).unwrap();
    m.advance(now + GROUP - 1);
    assert!(m.can_stats(Can1).bus_off);
    m.advance(now + GROUP);
    assert!(!m.can_stats(Can1).bus_off);
    assert_eq!(m.can_stats(Can1).history.recovered, 1);
}

#[test]
fn incoming_waveform_breaks_partial_groups_without_delivering_a_frame() {
    let (mut m, t) = disconnected(false);
    let at = t + 18 * BIT;
    let rx = Frame::extended(0x1288ff, &[255; 8]).unwrap();
    m.advance(at - 1);
    m.enqueue(Can1, Node::Vehicle, rx, at - 1);
    let end = at + BIT * u64::from(rx.wire_bits());
    let trace = m.advance(end);
    assert_eq!(trace.traffic.len(), 1);
    assert_eq!(trace.traffic[0].transfer.start, at);
    assert_eq!(trace.traffic[0].outcome, Outcome::Inactive);
    assert_eq!(m.can_stats(Can1).received, 0);
    assert_eq!(m.peek(ECR, Word), Some(1));
    // Eight recessive bits after ACK and three intermission bits.
    m.advance(end + 3 * BIT);
    assert_eq!(m.peek(ECR, Word), Some(2));
    let restart = end + 3 * BIT + 126 * GROUP;
    m.advance(t + FULL);
    assert!(m.can_stats(Can1).bus_off);
    m.advance(restart - 1);
    assert_eq!(m.peek(ECR, Word), Some(127));
    m.advance(restart);
    assert_eq!(m.can_stats(Can1).history.recovered, 1);
    assert_eq!(m.peek(ECR, Word), Some(0));
}

#[test]
fn halt_preserves_full_groups_and_reset_discards_controller_state_only() {
    let (mut m, t) = disconnected(false);
    let off = t + 3 * GROUP + 5 * BIT;
    m.advance(off);
    m.write(B, Word, 0x5000_0000 | RUN, off).unwrap();
    m.advance(off + FULL);
    assert_eq!(m.peek(ECR, Word), Some(3));
    m.write(B, Word, RUN, off + FULL).unwrap();
    m.advance(off + FULL + 125 * GROUP - 1);
    assert!(m.can_stats(Can1).bus_off);
    m.advance(off + FULL + 125 * GROUP);
    assert_eq!(m.can_stats(Can1).history.recovered, 1);
    let mut m = start(true);
    m.advance(t);
    let mut soft = m.clone();
    soft.write(B, Word, 1 << 25, t).unwrap();
    assert!(!soft.can_stats(Can1).bus_off);
    assert_eq!(soft.can_stats(Can1).history.soft_resets, 1);
    assert_eq!(soft.can_stats(Can1).history.last_entry, Some(t));
    assert_eq!(soft.can_stats(Can1).history.last_exit, Some(t));
    assert_eq!(soft.can_stats(Can1).history.recovered, 0);
    assert!(soft.can_stats(Can1).tx_fault);
    assert_eq!(soft.peek(ECR, Word), Some(0));
    m.reset_at(ResetCause::Software, t);
    assert!(m.can_stats(Can1).tx_fault);
    assert!(!m.can_stats(Can1).bus_off);
    assert_eq!(m.peek(ECR, Word), Some(0));
    let log = m.can_stats(Can1).history;
    assert_eq!(
        (log.entries, log.recovered, log.soft_resets, log.mcu_resets),
        (1, 0, 0, 1)
    );
    assert_eq!(log.last_exit, Some(t));
    assert_eq!(log.bit_errors, 32);
}

#[test]
fn the_fault_is_sampled_at_local_start_and_does_not_affect_loopback_or_peers() {
    let mut m = start(true);
    let peer = Frame::new(0x7, &[0]).unwrap();
    m.enqueue(Can1, Node::Vehicle, peer, 0);
    m.advance(1);
    m.set_tx_fault(Can1, false);
    let done = m.advance(50000);
    assert_eq!(done.traffic.len(), 2);
    assert_eq!(done.traffic[0].transfer.ack, Acknowledgement::Dominant);
    assert_eq!(done.transmitted, [frame()]);
    let mut m = start(false);
    m.advance(1);
    m.set_tx_fault(Can1, false);
    let done = m.advance(50000);
    assert_eq!(done.traffic.len(), 2);
    assert_eq!(done.traffic[0].outcome, Outcome::BitError);
    assert_eq!(done.transmitted, [frame()]);
    assert_eq!(m.can_stats(Can1).tx_error_count, 7);
    let mut m = start(true);
    m.write(CTRL, Word, TIMING | 0x1000, 0).unwrap();
    let done = m.advance(50000);
    assert_eq!(done.traffic.len(), 1);
    assert_eq!(done.traffic[0].outcome, Outcome::Loopback);
    assert_eq!(m.can_stats(Can1).history.bit_errors, 0);
}
