//! Single-run bench. Preserve the distinction between a host limit,
//! a missing hardware model, a guest exception and a guest reset.
use super::{Button, Coverage, Execution, Options, setup};
use crate::output;
use full_emulator::{Bench, Progress};
use ipc_core::{ExecutionError, REFERENCE_HZ};
use std::time::Instant;

fn observe(bench: &mut Bench, run: &Execution) -> Result<Progress, ExecutionError> {
    let until = run.until_screen;
    let initial = if let Some(ms) = run.duration {
        bench.run_for(ms, until)?
    } else {
        bench.run(run.steps.unwrap_or(64_000_000), until)?
    };
    if matches!(
        initial,
        Progress::Stopped | Progress::Standby | Progress::WaitingForClock
    ) || until && initial == Progress::Budget
    {
        return Ok(initial);
    }
    if run.idle > 0 {
        bench.vehicle.as_mut().unwrap().rpm = 800;
        if bench.run_ms(run.idle)? == Progress::Stopped {
            return Ok(Progress::Stopped);
        }
    }
    // [ASSUMPTION HOST-01] CLI tap lengths are a test stimulus.
    // Vehicle::button can be driven independently by another host.
    for &button in &run.keys {
        bench.vehicle.as_mut().unwrap().button = Some(button);
        if bench.run_ms(160)? == Progress::Stopped {
            return Ok(Progress::Stopped);
        }
        bench.vehicle.as_mut().unwrap().button = None;
        let release = if matches!(button, Button::Down | Button::Up) {
            220
        } else {
            320
        };
        if bench.run_ms(release)? == Progress::Stopped {
            return Ok(Progress::Stopped);
        }
    }
    Ok(initial)
}

pub(super) fn run(mut bench: Bench, opts: &Options) -> Result<(), String> {
    setup::observation(&mut bench, opts)?;
    let (mode, coverage, clocks, timing) = (
        opts.hardware.boot(),
        opts.hardware.coverage,
        opts.hardware.clocks,
        opts.hardware.timing,
    );
    let assumption = match timing {
        ipc_core::Timing::Fixed => "[CLOCK-01] four SYSCLK cycles per instruction",
        ipc_core::Timing::Core => "[CPU-04] estimated instruction-class costs",
        ipc_core::Timing::Board => "[CPU-04, CLOCK-05/06] estimated issue and memory costs",
    };
    println!("Mode   {mode:?} / {coverage:?}   {assumption}");
    println!(
        "Timing [CLOCK-02] Crystal {} Hz, modeled PLL acquisition {} µs",
        clocks.crystal_hz.map_or(0, |v| v.get()),
        clocks.lock_us
    );
    let start = Instant::now();
    let result = observe(&mut bench, &opts.run);
    let wall = start.elapsed().as_secs_f64();
    let modeled = bench.machine.cycles() as f64 / REFERENCE_HZ as f64;
    output::report(&bench);
    if let Some(boot) = bench.boot_status() {
        println!(
            "Boot   since reset {} ticks   application code retired={}   populated LCD={}   standby={}",
            boot.since_reset,
            boot.application_executed,
            boot.populated,
            bench.machine.in_standby()
        );
    }
    if opts.run.target.is_some() || opts.run.history > 0 {
        output::debug(&bench)
    }
    println!(
        "Host   {wall:.4} s   {:.2}x modeled real time   {:.2} MIPS",
        modeled / wall,
        bench.machine.retired() as f64 / 1e6 / wall
    );
    if let Some(us) = opts.hardware.eeprom_us {
        println!("EEPROM [EEPROM-01] Assumed write and erase cycle {us} µs")
    }

    let reports = &opts.reports;
    reports.storage(&bench, true)?;
    if let Some(path) = &reports.can {
        output::can(&bench, path).map_err(|e| format!("CAN report: {e}"))?
    }
    reports.devices(&bench)?;
    classify(&bench, result, opts.run.until_screen)?;
    reports.screen(&bench)?;
    verdict(&bench, opts.synthetic(), coverage)
}

fn classify(
    bench: &Bench,
    result: Result<Progress, ExecutionError>,
    until: bool,
) -> Result<(), String> {
    match result {
        Err(ExecutionError::Checkstop(e)) => {
            return Err(format!(
                "GUEST CHECKSTOP  {:?} {:?} at {:#010x}, PC {:#010x}, MSR {:#010x}",
                e.access,
                e.width,
                e.address,
                bench.machine.regs().pc,
                bench.machine.regs().msr
            ));
        }
        Err(ExecutionError::Bus(e)) => {
            return Err(format!(
                "MODEL STOP {:?} {:?} {:?} at {:#010x}, PC {:#010x}",
                e.kind,
                e.access,
                e.width,
                e.address,
                bench.machine.regs().pc
            ));
        }
        Err(other) => {
            return Err(format!(
                "MODEL STOP {} at PC {:#010x}",
                full_emulator::execution_issue(other),
                bench.machine.regs().pc
            ));
        }
        Ok(Progress::WaitingForClock) => {
            return Err("INCONCLUSIVE: mapped graphics read is waiting for the peripheral clock. Use --run-ms to advance other devices.".into())
        }
        Ok(Progress::Standby) if until => {
            return Err("INCONCLUSIVE: processor in standby before a populated frame. Use a duration to advance external time".into());
        }
        Ok(Progress::Budget) if until => {
            return Err("INCONCLUSIVE: host budget ended before a populated frame".into());
        }
        _ => {}
    }
    if bench.machine.checkstops() != 0 {
        println!(
            "GUEST CHECKSTOP observed. Reset controller restarted the core. Hardware response unverified."
        );
    }

    Ok(())
}

fn verdict(bench: &Bench, synthetic: bool, coverage: Coverage) -> Result<(), String> {
    if let Some(armed) = bench.debug.target() {
        return Err(format!(
            "INCONCLUSIVE: observation ended before reaching {armed}"
        ));
    }
    if bench.debug.hit().is_some() {
        println!("Debugger stopped at the requested boundary. Hardware equivalence unverified.");
    } else if synthetic {
        if !bench.display.as_ref().is_some_and(|f| {
            f.width == 480 && f.height == 272 && f.layers == 1 && f.non_background == 122820
        }) {
            return Err("self-test framebuffer mismatch".into());
        }
        println!("PASS synthetic CPU and LCD. Use --help for firmware options.");
    } else if !bench
        .machine
        .board()
        .peripherals()
        .assumed_writes
        .is_empty()
    {
        println!("INCONCLUSIVE for hardware equivalence. [MAP-01] Assumed unused write response.");
    } else if coverage == Coverage::Compatibility
        && (!bench.machine.board().peripherals().unmodeled.is_empty()
            || !bench
                .machine
                .board()
                .peripherals()
                .transfer_errors
                .is_empty())
    {
        println!("INCONCLUSIVE for hardware equivalence. Compatibility handling was used.");
    } else {
        println!("Host observation complete. Hardware equivalence unverified.")
    }
    Ok(())
}
