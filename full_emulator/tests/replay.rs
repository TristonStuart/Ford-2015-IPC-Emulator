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
    b.set_event_depth(2);
    b.debug.set_depth(2);
    b.debug.arm(Some(debugger::Target::Reset));
    assert_eq!(b.run(10, false).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.regs().pc, 8);
    assert_eq!(b.machine.last_checkstop().unwrap().pc, 16);
    {
        let log = b.event_history().unwrap();
        assert_eq!((log.total(), log.dropped()), (3, 1));
        let mut rows = log.rows();
        let fault = rows.next().unwrap();
        assert_eq!(
            (fault.event.kind, fault.event.instruction, fault.event.value),
            ("Checkstop", Some(16), Some(0xc3fa0020))
        );
        let reset = rows.next().unwrap();
        assert_eq!(
            (reset.event.kind, reset.event.reason.as_str()),
            ("Reset", "Checkstop")
        );
        assert_eq!(fault.boundary, reset.boundary);
        assert_eq!((reset.tick, reset.boundary.pc), (fault.tick, 8));
    }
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

#[test]
fn address_observation_counts_failures_without_guessing_which_routine_ran() {
    use images::{ImageSet, PBL_SIZE, Slot};
    let mut bytes = vec![0xff; PBL_SIZE];
    bytes[..4].copy_from_slice(&0x005a005au32.to_be_bytes());
    bytes[4..8].copy_from_slice(&0x12340002u32.to_be_bytes());
    let mut set = ImageSet::default();
    set.put(Slot::Pbl, &bytes).unwrap();
    let mut b = Bench::new(Machine::new(&set, Boot::Reset, Coverage::Strict).unwrap());
    b.regions = Some(Default::default());
    assert!(b.run(10, false).is_err());
    let rows = b.regions.as_ref().unwrap().rows();
    assert_eq!(
        (rows[3].attempts, rows[3].retired, rows[3].entries),
        (1, 0, 1)
    );
    assert!(rows[..3].iter().all(|row| row.first.is_none()));
}
#[test]
fn program_counter_regions_are_based_on_the_fetch_address_and_observation_is_passive() {
    use full_emulator::regions;
    for (pc, name) in [
        (0, "PBL"),
        (0x7ffe, "PBL"),
        (0x8000, "Application"),
        (0xffffe, "Application"),
        (0x100000, "Other"),
        (0x40000000, "SRAM"),
        (0x4000bffe, "SRAM"),
        (0x4000c000, "Other"),
    ] {
        assert_eq!(regions::label(pc), name)
    }
    let mut base =
        Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    let mut traced = base.clone();
    traced.regions = Some(Default::default());
    base.run_ms(25).unwrap();
    traced.run_ms(8).unwrap();
    traced.run_ms(17).unwrap();
    assert_eq!(base.machine.regs(), traced.machine.regs());
    assert_eq!(base.display, traced.display);
    let first = traced.regions.unwrap().rows()[0];
    assert_eq!(first.entries, 1);
    assert_eq!(first.attempts, 100000);
    assert_eq!(first.retired, traced.machine.retired());
    // Reading graphics in the compositor must not count as CPU/DMA.
    assert_eq!(traced.machine.board().graphics_reads(), 0);
    assert_eq!(traced.machine.board().data_flash_reads(), 0)
}
#[test]
fn an_exception_break_preserves_the_unretired_multiple_operand_fault() {
    use images::{ImageSet, PBL_SIZE, Slot};
    let mut bytes = vec![0xff; PBL_SIZE];
    for (i, word) in [0x005a005au32, 8, 0x1b800801].into_iter().enumerate() {
        bytes[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    let mut set = ImageSet::default();
    set.put(Slot::Pbl, &bytes).unwrap();
    let mut b = Bench::new(Machine::new(&set, Boot::Reset, Coverage::Strict).unwrap());
    b.debug.arm(Some(debugger::Target::Exception));
    assert_eq!(b.run(1000, false).unwrap(), Progress::Stopped);
    assert_eq!(b.machine.regs().pc, 0x50);
    assert_eq!(b.machine.regs().srr0, 8);
    assert_eq!(b.machine.retired(), 0);
    assert_eq!(
        b.machine.last_exception().unwrap().kind,
        ipc_core::Exception::Alignment
    )
}

#[test]
fn variable_cycles_are_independent_of_ms_chunking_and_host_decoding() {
    use ipc_core::Timing;
    let images = synthetic::pattern();
    for mode in [Timing::Core, Timing::Board] {
        let mut x = Bench::new(Machine::new(&images, Boot::Reset, Coverage::Strict).unwrap());
        x.machine.set_timing(mode);
        x.vehicle = Some(vehicle::Vehicle::default());
        x.traffic = Some(Vec::new());
        let mut y = x.clone();
        y.machine.set_decode_cache(false);
        y.debug.set_depth(8);
        x.run_ms(35).unwrap();
        for _ in 0..35 {
            y.run_ms(1).unwrap();
        }
        assert_eq!(x.machine.cycles(), y.machine.cycles());
        assert_eq!(x.machine.retired(), y.machine.retired());
        assert_eq!(x.machine.regs(), y.machine.regs());
        assert_eq!(x.machine.cycle_counts(), y.machine.cycle_counts());
        assert_eq!(x.traffic, y.traffic);
        assert_eq!(x.display, y.display);
        assert!(x.display.unwrap().populated());
        let counts = x.machine.cycle_counts().unwrap();
        assert_eq!(counts.total() * 4, x.machine.cycles());
        assert_eq!(counts.flash_misses > 0, mode == Timing::Board);
        assert_eq!(counts.bridge_wait > 0, mode == Timing::Board);
    }
}
#[test]
fn timed_slot_budget_stops_at_the_display_and_supports_continuation() {
    let mut b =
        Bench::new(Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict).unwrap());
    b.machine.set_timing(ipc_core::Timing::Board);
    assert_eq!(b.run_for(40, true).unwrap(), Progress::PopulatedFrame);
    let first = b.machine.cycles();
    assert!((16 * 64000..17 * 64000).contains(&first));
    b.run_ms(1).unwrap();
    assert!((64000..64008).contains(&(b.machine.cycles() - first)));
    let previous = b.machine.cycle_counts().unwrap().total();
    b.machine.functional_reset();
    b.run(1, false).unwrap();
    assert_eq!(b.machine.cycle_counts().unwrap().total(), previous + 3)
}

#[test]
fn system_call_and_illegal_instruction_have_different_retirement_rules() {
    use images::{ImageSet, PBL_SIZE, Slot};
    let mut p = vec![0xff; PBL_SIZE];
    p[..4].copy_from_slice(&0x005a005au32.to_be_bytes());
    p[4..8].copy_from_slice(&8u32.to_be_bytes());
    p[8..12].copy_from_slice(&[0, 2, 0, 0]); // se_sc then se_illegal
    p[0x80..0x82].copy_from_slice(&[0, 8]); // se_rfi
    let mut set = ImageSet::default();
    set.put(Slot::Pbl, &p).unwrap();
    let mut b = Bench::new(Machine::new(&set, Boot::Reset, Coverage::Strict).unwrap());
    b.debug.arm(Some(debugger::Target::Exception));
    b.regions = Some(Default::default());
    assert_eq!(b.run(10, false).unwrap(), Progress::Stopped);
    assert_eq!(
        (
            b.machine.retired(),
            b.machine.exceptions(),
            b.machine.regs().pc
        ),
        (1, 1, 0x80)
    );
    b.debug.arm(Some(debugger::Target::Exception));
    assert_eq!(b.run(10, false).unwrap(), Progress::Stopped);
    assert_eq!(
        (
            b.machine.retired(),
            b.machine.exceptions(),
            b.machine.regs().pc
        ),
        (2, 2, 0x60)
    );
    assert_eq!(
        b.machine.last_exception().unwrap().kind,
        ipc_core::Exception::IllegalInstruction
    );
    let a = b.regions.unwrap().rows()[0];
    assert_eq!((a.attempts, a.retired), (3, 2))
}
