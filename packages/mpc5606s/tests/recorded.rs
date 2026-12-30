use can::{Channel::Can1, Frame, Node, Outcome, Recording, Sender};
use e200::Width::Word;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const B: u32 = 0xfffc4000;
fn ready() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 8);
    m.write(B + 4, Word, 0x01ba2043, 0).unwrap();
    m.write(B, Word, 0x3003f, 0).unwrap();
    m.write(B + 128, Word, 4 << 24, 0).unwrap();
    m
}
#[test]
fn exact_tick_and_pending_queue_survive_observation_boundaries() {
    let log = Recording::parse(
        b"(0.0) can1 123#FE\n(0.000001) can1 010#01\n(0.005) can1 003#09".as_slice(),
        64_000_000,
    )
    .unwrap();
    let mut a = ready();
    a.set_playback(Can1, log.playback(Can1, 731));
    let mut b = a.clone();
    let all = a.advance(400000).traffic;
    let mut parts = vec![];
    for now in [730, 731, 800, 10000, 20001, 300000, 320730, 400000] {
        parts.extend(b.advance(now).traffic)
    }
    assert_eq!(all, parts);
    assert_eq!(all[0].transfer.start, 731);
    assert_eq!(all[1].transfer.start, all[0].transfer.end + 384);
    assert_eq!(all[2].transfer.start, 320731);
    assert_eq!(all[0].outcome, Outcome::Received);
    assert_eq!(all[1].outcome, Outcome::Overrun);
    assert_eq!(all[2].outcome, Outcome::Overrun);
    assert_eq!(b.can_stats(Can1).released, 3);
}
#[test]
fn cpu_reset_keeps_an_external_transfer_and_the_next_input_without_accepting_the_tail() {
    let log = Recording::parse(
        b"(0.0) can1 123#AA\n(0.002) can1 234#BB".as_slice(),
        64_000_000,
    )
    .unwrap();
    let mut m = ready();
    m.set_playback(Can1, log.playback(Can1, 1));
    m.advance(400);
    m.reset_at(ResetCause::Software, 400);
    let tick = m.advance(200000);
    assert_eq!(tick.traffic.len(), 2);
    assert_eq!(tick.traffic[0].transfer.start, 1);
    assert_eq!(tick.traffic[1].transfer.start, 128001);
    assert_eq!(tick.traffic[0].outcome, Outcome::Inactive);
    assert_eq!(m.can_stats(Can1).released, 2);
}
#[test]
fn the_next_bus_start_is_defined_by_the_recording_or_normal_sender_whichever_is_first() {
    let log = Recording::parse(b"(0.0) can1 123#AA".as_slice(), 64_000_000).unwrap();
    let mut m = ready();
    m.set_playback(Can1, log.playback(Can1, 2001));
    m.enqueue(Can1, Node::Vehicle, Frame::new(0x200, &[]).unwrap(), 2000);
    assert_eq!(m.deadline(), 2001);
    let events = m.advance(50000).traffic;
    assert_eq!(events[0].transfer.sender, Sender::Recorded);
    assert_eq!(events[1].transfer.sender, Sender::Vehicle);
}
