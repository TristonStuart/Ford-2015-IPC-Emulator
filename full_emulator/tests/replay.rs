use debugger::Trace;
use full_emulator::{Bench, Progress, synthetic};
use images::Boot;
use ipc_core::{Coverage, Machine};

#[test]
fn trace_labels_and_slicing_cannot_change_execution() {
    let input = synthetic::pattern();
    let build = || Bench::new(Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap());
    let mut a = build();
    let mut b = build();
    b.trace = Some(Trace::new(&[
        (8, "entry"),
        (16, "observer"),
        (0x98, "loop"),
    ]));
    assert_eq!(a.run(320000, false).unwrap(), Progress::Budget);
    for n in [11, 523, 100000, 219466] {
        b.run(n, false).unwrap();
    }
    assert_eq!(b.trace.as_ref().unwrap().visits.len(), 3);
    assert_eq!(a.machine.regs(), b.machine.regs());
    assert_eq!(a.machine.cycles(), b.machine.cycles());
    assert_eq!(a.display, b.display);
    assert_eq!(a.machine.resets(), 0);
    let frame = a.display.unwrap();
    assert_eq!(frame.non_background, 122820);
    assert_eq!(&frame.rgba[..4], &[247, 247, 247, 255]);
    assert_eq!(frame.layers, 1);
}
#[test]
fn first_populated_frame_is_an_explicit_host_condition() {
    let mut b =
        Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    assert_eq!(b.run(300000, true).unwrap(), Progress::PopulatedFrame);
    assert_eq!(b.machine.scans(), 1);
    let cycle = b.machine.cycles();
    b.run(400000, false).unwrap();
    assert!(b.machine.scans() > 1);
    assert_eq!(b.first_lcd, Some(cycle));
}

#[test]
fn millisecond_budgets_track_reference_time_with_or_without_clock_observation() {
    let input = synthetic::pattern();
    let build = || Bench::new(Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap());
    let mut a = build();
    let mut b = build();
    b.observe_clock = Some(|_, state| assert_eq!(state.system_hz, 16_000_000));
    a.run_ms(2).unwrap();
    b.run_ms(1).unwrap();
    assert_eq!(b.machine.retired(), 4000);
    b.run_ms(1).unwrap();
    assert_eq!(a.machine.cycles(), 128000);
    assert_eq!(b.machine.cycles(), a.machine.cycles());
    assert_eq!(a.machine.regs(), b.machine.regs());
    assert_eq!(a.machine.retired(), b.machine.retired());
}

#[test]
fn a_stop_precedes_the_next_fetch_and_never_changes_the_program() {
    let make =
        || Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    let mut normal = make();
    let mut inspected = make();
    inspected.debug.set_depth(3);
    inspected.debug.arm(Some(debugger::Target::Pc(8)));
    assert_eq!(inspected.run(5, false).unwrap(), Progress::Stopped);
    assert_eq!(inspected.machine.cycles(), 0);
    assert_eq!(inspected.machine.retired(), 0);
    assert!(inspected.debug.history().is_empty());
    inspected.debug.arm(Some(debugger::Target::Pc(24)));
    assert_eq!(inspected.run_ms(20).unwrap(), Progress::Stopped);
    assert_eq!(inspected.machine.retired(), 4);
    assert_eq!(inspected.machine.regs().pc, 24);
    assert_eq!(
        inspected
            .debug
            .history()
            .iter()
            .map(|p| p.pc)
            .collect::<Vec<_>>(),
        [12, 16, 20]
    );
    assert_eq!(inspected.run(1, false).unwrap(), Progress::Budget);
    assert!(inspected.debug.hit().is_none());
    normal.run(100000, false).unwrap();
    inspected.run(99995, false).unwrap();
    assert_eq!(normal.machine.regs(), inspected.machine.regs());
    assert_eq!(normal.machine.retired(), inspected.machine.retired());
    assert_eq!(normal.machine.cycles(), inspected.machine.cycles());
    assert_eq!(normal.display, inspected.display);
}
#[test]
fn a_scan_break_includes_the_delivered_frame_and_resumes_once() {
    let mut b =
        Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    b.debug.arm(Some(debugger::Target::Scan));
    assert_eq!(b.run_ms(50).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.scans(), 1);
    assert!(b.display.as_ref().unwrap().populated());
    assert_eq!(b.first_lcd, Some(b.debug.hit().unwrap().position.tick));
    assert_eq!(b.run_ms(50).unwrap(), Progress::Budget);
    assert!(b.machine.scans() >= 3);
}

#[test]
fn strict_reset_stop_preserves_faulting_attempt_and_new_vector() {
    use images::{ImageSet, PBL_SIZE, Slot};
    let mut p = vec![0xff; PBL_SIZE];
    // Load the base of an absent peripheral slot into r3 and store r4.
    for (i, word) in [0x005a005au32, 8, 0x7078e3fa, 0x7060c020, 0x54830000]
        .into_iter()
        .enumerate()
    {
        p[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes())
    }
    let mut images = ImageSet::default();
    images.put(Slot::Pbl, &p).unwrap();
    let mut b = Bench::new(Machine::new(&images, Boot::Reset, Coverage::Strict).unwrap());
    b.debug.set_depth(2);
    b.debug.arm(Some(debugger::Target::Reset));
    assert_eq!(b.run(10, false).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.regs().pc, 8);
    assert_eq!(b.machine.last_checkstop().unwrap().pc, 16);
    let attempt = b.debug.history().back().unwrap();
    let hit = b.debug.hit().unwrap();
    assert_eq!(attempt.pc, 16);
    assert_eq!(attempt.retired, 2);
    assert_eq!(hit.position.retired, 2);
    assert_eq!(b.run(3, false).unwrap(), Progress::Budget);
    assert_eq!(b.machine.resets(), 2)
}

#[test]
fn fast_slices_and_uncached_observed_execution_agree_at_every_boundary() {
    let images = synthetic::pattern();
    let mut fast = Bench::new(Machine::new(&images, Boot::Reset, Coverage::Strict).unwrap());
    fast.vehicle = Some(vehicle::Vehicle::default());
    fast.traffic = Some(Vec::new());
    let mut reference = fast.clone();
    reference.machine.set_decode_cache(false);
    reference.debug.set_depth(16);
    for (budget, target) in [
        (10, None),
        (50, None),
        (70000, Some(debugger::Target::Scan)),
        (185003, None),
        (46128, None),
    ] {
        fast.debug.arm(target);
        reference.debug.arm(target);
        assert_eq!(fast.run(budget, false), reference.run(budget, false));
        assert_eq!(fast.machine.regs(), reference.machine.regs());
        assert_eq!(fast.machine.cycles(), reference.machine.cycles());
        assert_eq!(fast.machine.retired(), reference.machine.retired());
        assert_eq!(fast.machine.scans(), reference.machine.scans());
        assert_eq!(fast.machine.interrupts(), reference.machine.interrupts());
        assert_eq!(fast.debug.hit(), reference.debug.hit());
        assert_eq!(fast.display, reference.display);
        assert_eq!(fast.traffic, reference.traffic);
    }
}

#[test]
fn run_to_event_obeys_execution_slots_and_never_fetches_across_the_deadline() {
    let mut m = Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap();
    assert_eq!(m.run_to_event(0, 1000).unwrap().0, 0);
    assert_eq!(m.run_to_event(1000, 0).unwrap().0, 0);
    assert_eq!(m.run_to_event(1000, 33).unwrap().0, 3);
    assert_eq!((m.cycles(), m.retired(), m.regs().pc), (48, 3, 20));
    assert_eq!(m.run_to_event(4, 10000).unwrap().0, 4);
    assert_eq!((m.cycles(), m.retired()), (112, 7));
}
