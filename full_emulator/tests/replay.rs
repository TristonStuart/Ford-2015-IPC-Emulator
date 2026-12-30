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
        (0x6c, "loop"),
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
