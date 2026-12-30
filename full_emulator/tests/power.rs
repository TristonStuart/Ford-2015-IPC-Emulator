//! No host timers or firmware addresses in the sleep/wake path.
use debugger::Target;
use full_emulator::{Bench, Progress, synthetic};
use images::Boot;
use ipc_core::{
    CYCLES_PER_MS, Channel, Coverage, Frame, Machine, Node, Outcome, ResetCause, Timing,
};
fn bench() -> Bench {
    Bench::new(Machine::new(&synthetic::standby(), Boot::Reset, Coverage::Strict).unwrap())
}
#[test]
fn halted_slots_do_not_fake_history_or_time_and_standby_stops_once() {
    let mut b = bench();
    b.debug.set_depth(100);
    b.debug.arm(Some(Target::Standby));
    assert_eq!(b.run_ms(1).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.standby_entries(), 1);
    let start = b.machine.cycles();
    assert_eq!(b.machine.retired(), 45);
    assert_eq!(b.machine.last_standby(), Some(start));
    let history = b.debug.history().clone();
    assert_eq!(history.len(), 45);
    assert_eq!(b.run(u64::MAX, false).unwrap(), Progress::Standby);
    assert_eq!(b.machine.cycles(), start);
    assert_eq!(b.run_ms(300000).unwrap(), Progress::Budget);
    assert_eq!(b.machine.cycles(), start + 300000 * CYCLES_PER_MS);
    assert_eq!(b.machine.retired(), 45);
    assert_eq!(b.debug.history(), &history);
    assert_eq!(b.machine.scans(), 0);
    assert_eq!(b.machine.resets(), 0);
    assert_eq!(b.machine.interrupts(), 0);
    b.machine.drive_pin(26, true);
    b.machine.drive_pin(26, false);
    b.debug.arm(Some(Target::Reset));
    assert_eq!(b.run_ms(1).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.regs().pc, 8);
    assert_eq!(
        b.machine.last_wake(),
        Some((start + 300000 * CYCLES_PER_MS, 32))
    );
    assert_eq!(b.debug.history(), &history);
}
#[test]
fn a_bus_wake_restarts_at_the_selected_entry_and_discards_a_partial_frame() {
    for policy in [Timing::Fixed, Timing::Core, Timing::Board] {
        let mut b = bench();
        b.machine.set_timing(policy);
        b.traffic = Some(Vec::new());
        assert_eq!(b.run(500, false).unwrap(), Progress::Standby);
        let packet = Frame::new(0x321, &[0x12]).unwrap();
        b.machine.enqueue(Channel::Can0, Node::Adapter, packet);
        b.run_ms(5).unwrap();
        assert!(b.machine.in_standby());
        let before = b.machine.cycles();
        let snapshot = b.clone();
        for mut copy in [b, snapshot] {
            copy.debug.arm(Some(Target::Reset));
            copy.machine.enqueue(Channel::Can1, Node::Vehicle, packet);
            assert_eq!(copy.run_ms(1).unwrap(), Progress::Stopped);
            assert_eq!(copy.machine.regs().pc, 8);
            assert_eq!(
                copy.machine
                    .board()
                    .peek(0x4000_0000, ipc_core::Width::Word),
                Some(0x1020_3040)
            );
            assert_eq!(
                copy.machine
                    .board()
                    .peek(0x4000_2000, ipc_core::Width::Word),
                Some(0)
            );
            assert_eq!(copy.machine.retired(), 45);
            assert_eq!(copy.machine.last_wake(), Some((before + 1, 1 << 5)));
            assert_eq!(
                copy.machine.last_reset(),
                Some((before + 1, ResetCause::StandbyWake))
            );
            assert_eq!(copy.machine.board().peripherals().wake_flags(), 1 << 5);
            assert_eq!(copy.machine.board().peripherals().system_hz(), 16_000_000);
            assert_eq!(
                copy.machine
                    .board()
                    .peripherals()
                    .can_stats(Channel::Can1)
                    .received,
                0
            );
            assert_eq!(copy.traffic.as_ref().unwrap().len(), 1);
            // Stop after the wake frame has ended, before another external
            // frame. Further PB10 edges can arrive after the ROM re-arms it.
            copy.run_ms(1).unwrap();
            let traffic = copy.traffic.unwrap();
            assert_eq!(traffic.len(), 2);
            assert!(traffic.iter().all(|t| t.outcome == Outcome::Inactive));
            assert_eq!(traffic[1].transfer.start, before + 1);
        }
    }
}
