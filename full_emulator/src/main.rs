//! The first host is a headless bench. Run without images for a synthetic scan.
mod load;
mod output;
use debugger::{AJ_SYMBOLS, Trace};
use full_emulator::{Bench, Pacing, Progress, synthetic};
use images::{Boot, Encoding, ImageSet, Slot};
use ipc_core::{CYCLES_PER_MS, Coverage, ExecutionError, Machine};
use std::{env, path::PathBuf, process::ExitCode, time::Instant};
use vehicle::{Button, Vehicle};

const HELP: &str = "Ford 2015 IPC emulator · Rust bench
  cargo run --release                         Run the included synthetic LCD test
  cargo run --release -- --pbl FILE [--exe FILE] [--data FILE]
  cargo run --release -- --application-only --exe FILE [--data FILE]

  --as-built FILE          12 IPC As-Built rows from a .abt or .ab file
  --eeprom-logical FILE    Firmware-facing words (complemented once)
  --eeprom-physical FILE   Bytes in physical chip order
  --dflash FILE            64 KiB internal data flash
  --compat                 Count unmodeled register accesses and use storage fallback
                           Strict mode stops at the first unknown register by default
  --silent                 No virtual vehicle
  --trace-aj               Print passive first-visit labels from the AJ reference
  --steps N                Initial instruction budget (default 64 million)
  --until-screen           End the initial run at the first populated frame
  --idle-ms N              Then apply 800 rpm for N virtual milliseconds
  --keys right,down,ok     Then send comma-separated wheel taps
  --speed FACTOR           Pace virtual time, e.g. 1 or 2 (default unrestricted)
  --frame PATH.bmp         Save the last frame to a new BMP
  --mmio-report PATH.csv   Write the unmodeled register counts to a new CSV

Use raw images or unzipped .vbf files for the PBL, EXE and DATA slots.";

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let mut images = ImageSet::default();
    let (mut real, mut trace, mut until, mut silent) = (false, false, false, false);
    let mut mode = Boot::Reset;
    let mut coverage = Coverage::Strict;
    let mut budget = 64_000_000u64;
    let mut idle = 0u32;
    let mut keys = vec![];
    let (mut frame, mut mmio, mut rate) = (None, None, None);
    while let Some(arg) = args.next() {
        let flag = arg.to_str().ok_or("invalid argument")?;
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        let mut number = || {
            value()?
                .into_string()
                .map_err(|_| format!("invalid value for {flag}"))
        };
        let role = match flag {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--pbl" => Slot::Pbl,
            "--exe" => Slot::Application,
            "--data" => Slot::Graphics,
            "--dflash" => Slot::DataFlash,
            "--eeprom-logical" => Slot::Eeprom(Encoding::Logical),
            "--as-built" | "--eeprom-physical" => Slot::Eeprom(Encoding::Physical),
            "--application-only" => {
                mode = Boot::Application;
                continue;
            }
            "--compat" => {
                coverage = Coverage::Compatibility;
                continue;
            }
            "--trace-aj" => {
                trace = true;
                continue;
            }
            "--until-screen" => {
                until = true;
                continue;
            }
            "--silent" => {
                silent = true;
                continue;
            }
            "--steps" => {
                budget = number()?.parse().map_err(|_| "invalid step count")?;
                continue;
            }
            "--idle-ms" => {
                idle = number()?.parse().map_err(|_| "invalid duration")?;
                continue;
            }
            "--speed" => {
                rate = Some(number()?.parse::<f64>().map_err(|_| "invalid speed")?);
                continue;
            }
            "--frame" => {
                frame = Some(PathBuf::from(value()?));
                continue;
            }
            "--mmio-report" => {
                mmio = Some(PathBuf::from(value()?));
                continue;
            }
            "--keys" => {
                for key in number()?.split(',') {
                    keys.push(match key {
                        "up" => Button::Up,
                        "down" => Button::Down,
                        "left" => Button::Left,
                        "right" => Button::Right,
                        "ok" => Button::Ok,
                        _ => return Err("expected up, down, left, right or ok".into()),
                    })
                }
                continue;
            }
            _ => return Err(format!("Unknown option {flag}. Use --help.")),
        };
        let path = PathBuf::from(value()?);
        load::insert(&mut images, role, &path, flag == "--as-built")?;
        real = true;
    }
    if !real {
        if mode != Boot::Reset {
            return Err("application-only mode requires --exe".into());
        }
        println!("Synthetic CPU and LCD self-test. No vehicle firmware loaded.");
        images = synthetic::pattern();
        silent = true;
        until = true;
    }
    if silent && (idle != 0 || !keys.is_empty()) {
        return Err("wheel and idle inputs require the virtual vehicle".into());
    }
    if real {
        for slot in [
            Slot::Pbl,
            Slot::Application,
            Slot::Graphics,
            Slot::DataFlash,
            Slot::Eeprom(Encoding::Physical),
        ] {
            match images.get(slot) {
                Some(b) => println!(
                    "Input  {slot:?}   {} bytes   CRC32 {:08x}",
                    b.len(),
                    images::crc32(b)
                ),
                None => println!("Absent {slot:?}   erased model"),
            }
        }
    }
    let mut bench = Bench::new(Machine::new(&images, mode, coverage).map_err(|e| e.to_string())?);
    if !silent {
        bench.vehicle = Some(Vehicle::default())
    }
    if trace {
        bench.trace = Some(Trace::new(AJ_SYMBOLS))
    }
    if let Some(rate) = rate {
        bench.pacing = Pacing::paced(rate, 0)?
    }
    println!("Mode   {mode:?} / {coverage:?}   [CLOCK-01] 64 MHz, four cycles per instruction");
    let start = Instant::now();
    let result = (|| -> Result<Progress, ExecutionError> {
        let initial = bench.run(budget, until)?;
        if until && initial == Progress::Budget {
            return Ok(initial);
        }
        if idle > 0 {
            bench.vehicle.as_mut().unwrap().rpm = 800;
            bench.run(u64::from(idle) * CYCLES_PER_MS / 4, false)?;
        }
        // [ASSUMPTION HOST-01] CLI tap lengths are a test stimulus.
        // Vehicle::button can be driven independently by another host.
        for button in keys {
            bench.vehicle.as_mut().unwrap().button = Some(button);
            bench.run(160 * CYCLES_PER_MS / 4, false)?;
            bench.vehicle.as_mut().unwrap().button = None;
            let release = if matches!(button, Button::Down | Button::Up) {
                220
            } else {
                320
            };
            bench.run(release * CYCLES_PER_MS / 4, false)?;
        }
        Ok(initial)
    })();
    let wall = start.elapsed().as_secs_f64();
    let modeled = bench.machine.cycles() as f64 / 64e6;
    output::report(&bench);
    println!(
        "Host   {wall:.4} s   {:.2}x modeled real time   {:.2} MIPS",
        modeled / wall,
        bench.machine.retired() as f64 / 1e6 / wall
    );
    if let Some(path) = mmio {
        output::mmio(&bench, &path).map_err(|e| format!("MMIO export: {e}"))?
    }
    match result {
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
                "MODEL STOP {other:?} at PC {:#010x}",
                bench.machine.regs().pc
            ));
        }
        Ok(Progress::Budget) if until => {
            return Err("INCONCLUSIVE: host budget ended before a populated frame".into());
        }
        _ => {}
    }
    if let Some(path) = frame {
        let screen = bench
            .display
            .as_ref()
            .ok_or("no active scanout to export")?;
        output::screen(screen, &path).map_err(|e| format!("frame export: {e}"))?
    }
    if !real {
        if !bench.display.as_ref().is_some_and(|f| {
            f.width == 480 && f.height == 272 && f.layers == 1 && f.non_background == 122820
        }) {
            return Err("self-test framebuffer mismatch".into());
        }
        println!("PASS synthetic CPU and LCD. Use --help for firmware options.");
    } else if !bench.machine.board().peripherals().unmodeled.is_empty() {
        println!(
            "INCONCLUSIVE for hardware equivalence. [REG-01] Unmodeled registers used storage fallback."
        )
    } else {
        println!("Host observation complete. Hardware equivalence unverified.")
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
