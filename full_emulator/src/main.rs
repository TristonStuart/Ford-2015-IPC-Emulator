//! The first host is a headless bench. Run without images for a synthetic scan.
mod inputs;
mod load;
mod output;
mod scenario;
use debugger::{AJ_SYMBOLS, Trace};
use full_emulator::{Bench, Pacing, Progress, synthetic};
use images::{Boot, Encoding, ImageSet, Slot};
use ipc_core::{ClockConfig, Coverage, ExecutionError, Machine, REFERENCE_HZ};
use std::{env, path::PathBuf, process::ExitCode, time::Instant};
use vehicle::{Button, Vehicle};

const HELP: &str = "Ford 2015 IPC emulator · Rust bench
  cargo run --release                         Run the included synthetic LCD test
  cargo run --release -- --pbl FILE [--exe FILE] [--data FILE]
  cargo run --release -- --application-only --exe FILE [--data FILE]

  --as-built FILE          12 IPC As-Built rows from a .abt or .ab file
  --eeprom-logical FILE    Firmware-facing words (complemented once)
  --eeprom-physical FILE   Bytes in physical chip order
  --eeprom-cycle-us N      Word and array write or erase time (default 2000)
  --eeprom-report PATH     Record Microwire command timing and commit counts
  --save-logical PATH      Save committed virtual EEPROM in logical polarity
  --save-physical PATH     Save committed virtual EEPROM in chip polarity
  --dflash FILE            64 KiB internal data flash
  --save-dflash PATH       Save committed virtual data flash to a new file
  --boot-rom FILE          Optional 8 KiB MCU ROM or 16 KiB boot memory window
  --assume-unused-writes   Acknowledge only absent eMIOS and LIN1 filter writes
  --compat                 Log unknown MMIO and keep running through transfer errors
                           Strict mode delivers transfer errors and stops on unknown MMIO
  --check-inputs           Validate the selected inputs without running the guest
  --session                Drive the bench over standard input and output
  --scenario FILE          Run a text session with captures and expectations
  --artifacts DIR          Create a new local scenario report directory
  --silent                 No virtual vehicle
  --quiet-after-ms N|never Simulated module delay after key-off (default 10000)
  --crystal-hz N           External crystal in Hz (default 4000000, 0 for absent)
  --pll-lock-us N          Modeled acquisition interval, default 200 microseconds
  --pir HEX                Processor ID byte (single core default 00)
  --pvr HEX                Processor version value if known
  --svr HEX                System version value if known
  --trace-clocks           Report observed clock phases and frequencies
  --trace-aj               Print passive first-visit labels from the AJ reference
  --trace-regions          Count attempts and retirements by executable region
  --break TARGET           Stop at hex PC, standby, reset, exception, irq, irq@N, bus-off@0, bus-off@1 or scan
  --history N              Retain the last N attempted instruction positions
  --no-decode-cache        Decode every instruction for comparison runs
  --timing PROFILE         fixed (4 clocks), core, or board with estimated waits
  --steps N                Initial execution slots (fixed timing default 64 million)
  --run-ms N               Modeled duration instead (core and board default 4000 ms)
  --until-screen           End the initial run at the first populated frame
  --idle-ms N              Then apply 800 rpm for N virtual milliseconds
  --keys right,down,ok     Then send comma-separated wheel taps
  --speed FACTOR           Pace virtual time, e.g. 1 or 2 (default unrestricted)
  --frame PATH.bmp         Save the last frame to a new BMP
  --mmio-report PATH.csv   Save unknown registers and transfer errors by address
  --can-report PATH.csv    Save timed classic CAN traffic on both virtual buses
  --replay-can PATH        External nodes from a CAN report or compact candump log
  --replay-on 0|1          Route a single-channel recording to this wire
  --mix-vehicle            Keep the simulated modules running alongside the log
  --no-ack 0|1             Suppress peer ACK of IPC transmissions on this wire
  --tx-fault 0|1           Simulate a local CAN transmit readback fault on this wire
  --can0-rate N            CAN0 wire rate in bit/s (default 500000)
  --can1-rate N            CAN1 wire rate in bit/s (default 500000)
  --i2c-device N:HH        Attach a test register file at bus N, hex address HH
  --led-pair              Attach the modeled panel drivers on I2C1
  --dimmer N              BCM illumination byte (0–255, 0–12 tested levels)
  --lighting-report PATH   Save both drivers and white PWM levels (requires --led-pair)
  --pwm-report PATH.csv    Save active eMIOS PWM channels, counts and routed pins

Use raw images, .vbf or .zip packages for the PBL, EXE and DATA slots.";

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let mut images = ImageSet::default();
    let mut clocks = ClockConfig::default();
    let mut trace_clocks = false;
    let mut timing = ipc_core::Timing::Fixed;
    let mut regions = false;
    let mut cycle = None;
    let mut chip_log = None;
    let mut chip_outputs = Vec::new();
    let mut data_output = None;
    let mut session = false;
    let mut check_inputs = false;
    let mut formats = [""; 6];
    let mut scenario_path = None;
    let mut artifacts = None;
    let mut target = None;
    let mut history = 0;
    let mut cache = true;
    let mut pwm = None;
    let mut can_log = None;
    let mut identity = ipc_core::Identity::default();
    let mut peers = std::collections::BTreeSet::new();
    let mut led_pair = false;
    let mut lighting_report = None;
    let mut dimmer = None;
    let mut rates = [500_000; 2];
    let mut explicit_rates = [false; 2];
    let mut recording = None;
    let mut route = None;
    let mut mix = false;
    let mut quiet_after = None;
    let mut peer_ack = [true; 2];
    let mut tx_fault = [false; 2];
    let (mut real, mut trace, mut until, mut silent) = (false, false, false, false);
    let mut mode = Boot::Reset;
    let mut coverage = Coverage::Strict;
    let mut budget: Option<u64> = None;
    let mut duration: Option<u32> = None;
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
            "--boot-rom" => Slot::BootRom,
            "--eeprom-logical" => Slot::Eeprom(Encoding::Logical),
            "--as-built" | "--eeprom-physical" => Slot::Eeprom(Encoding::Physical),
            "--application-only" => {
                mode = Boot::Application;
                continue;
            }
            "--scenario" => {
                if scenario_path.replace(PathBuf::from(value()?)).is_some() {
                    return Err("use one --scenario".into());
                }
                continue;
            }
            "--artifacts" => {
                if artifacts.replace(PathBuf::from(value()?)).is_some() {
                    return Err("use one --artifacts directory".into());
                }
                continue;
            }
            "--check-inputs" => {
                check_inputs = true;
                continue;
            }
            "--session" => {
                session = true;
                continue;
            }
            "--pir" | "--pvr" | "--svr" => {
                let text = number()?;
                let digits = text
                    .strip_prefix("0x")
                    .or_else(|| text.strip_prefix("0X"))
                    .unwrap_or(&text);
                if digits.is_empty()
                    || digits.len() > 8
                    || !digits.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(format!("expected a hexadecimal value for {flag}"));
                }
                let v = u32::from_str_radix(digits, 16).map_err(|_| format!("invalid {flag}"))?;
                match flag {
                    "--pir" => {
                        identity.core = v.try_into().map_err(|_| "--pir must fit one byte")?
                    }
                    "--pvr" => identity.processor_version = Some(v),
                    _ => identity.system_version = Some(v),
                }
                continue;
            }
            "--led-pair" => {
                led_pair = true;
                continue;
            }
            "--dimmer" => {
                dimmer = Some(
                    number()?
                        .parse::<u8>()
                        .map_err(|_| "expected an illumination byte from 0 to 255")?,
                );
                continue;
            }
            "--lighting-report" => {
                lighting_report = Some(PathBuf::from(value()?));
                continue;
            }
            "--i2c-device" => {
                let config = number()?;
                let (port, id) = config.split_once(':').ok_or("expected bus:hex_address")?;
                let index = port
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < 4)
                    .ok_or("expected I2C port 0 to 3")?;
                let address = u8::from_str_radix(id.trim_start_matches("0x"), 16)
                    .ok()
                    .filter(|v| *v < 128)
                    .ok_or("expected a 7-bit I2C address in hex")?;
                if !peers.insert((index, address)) {
                    return Err(format!("duplicate device at I2C{index}/{address:#04x}"));
                }
                continue;
            }
            "--compat" | "--assume-unused-writes" => {
                if coverage != Coverage::Strict {
                    return Err("select only one coverage mode".into());
                }
                coverage = if flag == "--compat" {
                    Coverage::Compatibility
                } else {
                    Coverage::AssumeUnusedWrites
                };
                continue;
            }
            "--crystal-hz" => {
                let hz = number()?
                    .parse::<u32>()
                    .map_err(|_| "invalid crystal frequency")?;
                clocks.crystal_hz = std::num::NonZeroU32::new(hz);
                continue;
            }
            "--pll-lock-us" => {
                clocks.lock_us = number()?.parse().map_err(|_| "invalid lock interval")?;
                continue;
            }
            "--trace-clocks" => {
                trace_clocks = true;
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
                budget = Some(number()?.parse().map_err(|_| "invalid step count")?);
                continue;
            }
            "--run-ms" => {
                duration = Some(number()?.parse().map_err(|_| "invalid duration")?);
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
            "--replay-can" => {
                if recording.is_some() {
                    return Err("supply one recording per session".into());
                }
                recording = Some(PathBuf::from(value()?));
                continue;
            }
            "--quiet-after-ms" => {
                let ms = number()?;
                quiet_after = Some(if ms == "never" {
                    None
                } else {
                    Some(
                        ms.parse::<u32>()
                            .map_err(|_| "expected a nonnegative delay in ms or never")?,
                    )
                });
                continue;
            }
            "--mix-vehicle" => {
                mix = true;
                continue;
            }
            "--replay-on" => {
                route = Some(match number()?.as_str() {
                    "0" => ipc_core::Channel::Can0,
                    "1" => ipc_core::Channel::Can1,
                    _ => return Err("expected replay wire 0 or 1".into()),
                });
                continue;
            }
            "--can-report" => {
                can_log = Some(PathBuf::from(value()?));
                continue;
            }
            "--eeprom-cycle-us" => {
                cycle = Some(
                    number()?
                        .parse::<u32>()
                        .map_err(|_| "expected an EEPROM cycle in microseconds")?,
                );
                continue;
            }
            "--eeprom-report" => {
                chip_log = Some(PathBuf::from(value()?));
                continue;
            }
            "--save-logical" | "--save-physical" => {
                let fmt = if flag == "--save-logical" {
                    Encoding::Logical
                } else {
                    Encoding::Physical
                };
                chip_outputs.push((fmt, PathBuf::from(value()?)));
                continue;
            }
            "--save-dflash" => {
                if data_output.replace(PathBuf::from(value()?)).is_some() {
                    return Err("supply one data flash output path".into());
                }
                continue;
            }
            "--timing" => {
                timing = match number()?.as_str() {
                    "fixed" => ipc_core::Timing::Fixed,
                    "core" => ipc_core::Timing::Core,
                    "board" => ipc_core::Timing::Board,
                    _ => return Err("expected fixed, core or board timing".into()),
                };
                continue;
            }
            "--trace-regions" => {
                regions = true;
                continue;
            }
            "--no-decode-cache" => {
                cache = false;
                continue;
            }
            "--break" => {
                if target.is_some() {
                    return Err("specify one stop condition".into());
                }
                target = Some(number()?.parse::<debugger::Target>()?);
                continue;
            }
            "--history" => {
                history = number()?
                    .parse::<usize>()
                    .map_err(|_| "expected an unsigned history depth")?;
                continue;
            }
            "--no-ack" | "--tx-fault" => {
                let bus = match number()?.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err("expected wire 0 or 1".into()),
                };
                if flag == "--tx-fault" {
                    tx_fault[bus] = true;
                } else {
                    peer_ack[bus] = false;
                }
                continue;
            }
            "--can0-rate" | "--can1-rate" => {
                let n = usize::from(flag == "--can1-rate");
                explicit_rates[n] = true;
                rates[n] = number()?.parse().map_err(|_| "invalid bus rate")?;
                continue;
            }
            "--pwm-report" => {
                pwm = Some(PathBuf::from(value()?));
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
        formats[role.index()] = load::insert(&mut images, role, &path, flag == "--as-built")?;
        real = true;
    }
    if check_inputs && (session || scenario_path.is_some()) {
        return Err("use --check-inputs separately from --session and --scenario".into());
    }
    if artifacts.is_some() && scenario_path.is_none() {
        return Err("--artifacts requires --scenario".into());
    }
    if scenario_path.is_some() {
        if session {
            return Err("choose --session or --scenario".into());
        }
        if duration.is_some() || budget.is_some() || until || idle != 0 || !keys.is_empty() {
            return Err("put run, step and wheel commands in the scenario".into());
        }
        session = true;
    }
    if budget.is_some() && duration.is_some() {
        return Err("choose either --steps or --run-ms".into());
    }
    if budget.is_none() && duration.is_none() && timing != ipc_core::Timing::Fixed {
        duration = Some(4000)
    }
    if !real {
        if mode != Boot::Reset {
            return Err("application-only mode requires --exe".into());
        }
        if !session && !check_inputs {
            println!("Synthetic CPU and LCD self-test. No vehicle firmware loaded.");
        }
        images = synthetic::pattern();
        silent = true;
        if target.is_none() {
            until = true;
        }
    }
    if recording.is_none() && (mix || route.is_some()) {
        return Err("--mix-vehicle and --replay-on require --replay-can".into());
    }
    if mix && silent {
        return Err("mixing a CAN recording requires the virtual vehicle".into());
    }
    let external_only = recording.is_some() && !mix;
    if (silent || external_only) && (idle != 0 || !keys.is_empty()) {
        return Err("wheel and idle inputs require the virtual vehicle".into());
    }
    if real && !check_inputs && (!session || scenario_path.is_some()) {
        for slot in [
            Slot::Pbl,
            Slot::Application,
            Slot::Graphics,
            Slot::DataFlash,
            Slot::BootRom,
            Slot::Eeprom(Encoding::Physical),
        ] {
            match images.get(slot) {
                Some(b) => println!(
                    "Input  {slot:?}   {} bytes   CRC32 {:08x}",
                    b.len(),
                    images::crc32(b)
                ),
                None if slot == Slot::BootRom => println!("Absent BootRom   contents unknown"),
                None => println!("Absent {slot:?}   erased model"),
            }
        }
    }
    let mut bench = Bench::new(
        Machine::with_clocks(&images, mode, coverage, clocks).map_err(|e| e.to_string())?,
    );
    if let Some(path) = recording {
        let log = load::recording(&path, route)?;
        for bus in ipc_core::Channel::ALL {
            let i = bus as usize;
            if let Some(rate) = log.rate(bus) {
                if !explicit_rates[i] {
                    rates[i] = rate;
                } else if rates[i] != rate {
                    eprintln!(
                        "CAN{i} configured rate {} overrides recorded {} bit/s",
                        rates[i], rate
                    )
                }
            }
        }
        eprintln!(
            "CAN input {:?}   {} external releases   {} previous IPC rows excluded [LOG-01]   generated CAN {}",
            log.format,
            log.len(),
            log.excluded_ipc,
            if mix { "on" } else { "off" }
        );
        bench.generated_can = mix;
        bench.play(&log);
    }
    if session && history > full_emulator::session::HISTORY_LIMIT {
        return Err("session history supports up to 4096 instruction positions".into());
    }
    if let Some(us) = cycle {
        bench.machine.set_eeprom_cycle_us(us)
    }
    if chip_log.is_some() {
        bench.machine.trace_eeprom(true)
    }
    bench.machine.set_decode_cache(cache);
    bench.machine.set_timing(timing);
    if regions {
        bench.regions = Some(Default::default())
    }
    bench.machine.set_identity(identity);
    bench.debug.arm(target);
    bench.debug.set_depth(history);
    if !led_pair && lighting_report.is_some() {
        return Err("--lighting-report requires --led-pair".into());
    }
    if dimmer.is_some() && (silent || !bench.generated_can) {
        return Err("--dimmer requires generated vehicle traffic".into());
    }
    for (index, address) in peers {
        bench.machine.attach_i2c(index, address, [0; 256]);
        eprintln!("Model  [I2C-01] Synthetic register device on I2C{index} at {address:#04x}");
    }
    if session && scenario_path.is_none() && trace_clocks {
        return Err("use session metadata for clock observations".into());
    }
    if trace_clocks {
        bench.observe_clock = Some(|tick, c| {
            println!(
                "Clock  {:>12} ticks   {:?}   {} Hz   {} transitions   ME_PS {:08x?}",
                tick, c.phase, c.system_hz, c.completed, c.peripheral_masks
            )
        });
    }
    if can_log.is_some() {
        bench.traffic = Some(Vec::new());
    }
    for (channel, hz) in ipc_core::Channel::ALL.into_iter().zip(rates) {
        bench
            .machine
            .set_peer_ack(channel, peer_ack[channel as usize]);
        bench
            .machine
            .set_tx_fault(channel, tx_fault[channel as usize]);
        if !bench.machine.set_wire_rate(channel, hz) {
            return Err("invalid bus rate".into());
        }
    }
    if led_pair {
        if !bench.machine.attach_lighting() {
            return Err("LED pair needs both I2C1 addresses 0x60 and 0x61 free".into());
        }
        eprintln!("Model  [LED-03] PCA9952/55 lighting experiment on I2C1");
    }
    if !silent {
        let mut car = Vehicle::default();
        if let Some(level) = dimmer {
            car.dimmer = level
        }
        if let Some(delay) = quiet_after {
            car.quiet_after_ms = delay;
        }
        bench.vehicle = Some(car)
    } else if quiet_after.is_some() {
        return Err("--quiet-after-ms requires the virtual vehicle".into());
    }
    if check_inputs {
        // All firmware, recording and device options have been
        // validated. Exit before creating outputs or executing a slot.
        inputs::report(&images, &bench, &formats, mode, real);
        return Ok(());
    }
    if session {
        let source = scenario_path
            .as_ref()
            .map(|path| {
                if path == std::path::Path::new("-") {
                    std::io::read_to_string(std::io::stdin().lock())
                } else {
                    std::fs::read_to_string(path)
                }
            })
            .transpose()
            .map_err(|e| format!("scenario input: {e}"))?;
        let files = artifacts
            .as_deref()
            .map(scenario::Artifacts::create)
            .transpose()
            .map_err(|e| format!("choose a new artifact directory: {e}"))?;
        let mut verdict = Ok(());
        let mut stream = can_log
            .as_ref()
            .map(|p| output::private_output(p).map(std::io::BufWriter::new))
            .transpose()
            .map_err(|e| format!("CAN report: {e}"))?;
        let report = stream.as_mut().map(|s| s as &mut dyn std::io::Write);
        let last = if let Some(source) = source {
            if trace {
                bench.trace = Some(Trace::new(AJ_SYMBOLS))
            }
            if let Some(rate) = rate {
                bench.pacing = Pacing::paced(rate, 0)?
            }
            println!("Scenario   {mode:?}   {coverage:?}   {}", timing.name());
            let (last, result) = scenario::run(bench, &source, files, report);
            verdict = result;
            last
        } else {
            full_emulator::session::serve_recorded(
                bench,
                std::io::stdin().lock(),
                std::io::stdout().lock(),
                report,
            )?
        };
        if scenario_path.is_some() {
            output::report(&last);
            if last.debug.hit().is_some() || history > 0 {
                output::debug(&last)
            }
        }
        if let Some(path) = mmio {
            output::mmio(&last, &path).map_err(|e| format!("MMIO export: {e}"))?
        }
        if let Some(path) = lighting_report {
            output::lighting(&last, &path).map_err(|e| format!("LED report: {e}"))?;
        }
        if let Some(path) = pwm {
            output::pwm(&last, &path).map_err(|e| format!("PWM export: {e}"))?
        }
        if let Some(path) = chip_log {
            output::eeprom_report(&last, &path).map_err(|e| format!("EEPROM timing report: {e}"))?
        }
        if let Some(path) = data_output {
            output::save_data(&last, &path)
                .map_err(|e| format!("virtual data flash snapshot: {e}"))?;
        }
        for (format, path) in chip_outputs {
            output::save_chip(&last, format, &path)
                .map_err(|e| format!("virtual EEPROM snapshot: {e}"))?;
        }
        if let Some(path) = frame {
            output::screen(
                last.display.as_ref().ok_or("no active scanout to export")?,
                &path,
            )
            .map_err(|e| format!("frame export: {e}"))?;
        }
        return verdict;
    }
    if trace {
        bench.trace = Some(Trace::new(AJ_SYMBOLS))
    }
    if let Some(rate) = rate {
        bench.pacing = Pacing::paced(rate, 0)?
    }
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
    let result = (|| -> Result<Progress, ExecutionError> {
        let initial = if let Some(ms) = duration {
            bench.run_for(ms, until)?
        } else {
            bench.run(budget.unwrap_or(64_000_000), until)?
        };
        if matches!(initial, Progress::Stopped | Progress::Standby)
            || until && initial == Progress::Budget
        {
            return Ok(initial);
        }
        if idle > 0 {
            bench.vehicle.as_mut().unwrap().rpm = 800;
            if bench.run_ms(idle)? == Progress::Stopped {
                return Ok(Progress::Stopped);
            }
        }
        // [ASSUMPTION HOST-01] CLI tap lengths are a test stimulus.
        // Vehicle::button can be driven independently by another host.
        for button in keys {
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
    })();
    let wall = start.elapsed().as_secs_f64();
    let modeled = bench.machine.cycles() as f64 / REFERENCE_HZ as f64;
    output::report(&bench);
    if target.is_some() || history > 0 {
        output::debug(&bench)
    }
    println!(
        "Host   {wall:.4} s   {:.2}x modeled real time   {:.2} MIPS",
        modeled / wall,
        bench.machine.retired() as f64 / 1e6 / wall
    );
    if let Some(us) = cycle {
        println!("EEPROM [EEPROM-01] Assumed write and erase cycle {us} µs")
    }
    if let Some(path) = chip_log {
        output::eeprom_report(&bench, &path).map_err(|e| format!("EEPROM timing report: {e}"))?;
    }
    if let Some(path) = data_output {
        output::save_data(&bench, &path)
            .map_err(|e| format!("virtual data flash snapshot: {e}"))?;
    }
    for (format, path) in chip_outputs {
        output::save_chip(&bench, format, &path)
            .map_err(|e| format!("virtual EEPROM snapshot: {e}"))?;
        println!(
            "EEPROM Saved committed {format:?} words at tick {}",
            bench.machine.cycles()
        );
        if let Some(end) = bench.machine.board().eeprom().busy_until() {
            println!("EEPROM Pending operation due at tick {end} is absent from the saved copy");
        }
    }
    if let Some(path) = can_log {
        output::can(&bench, &path).map_err(|e| format!("CAN report: {e}"))?
    }
    if let Some(path) = mmio {
        output::mmio(&bench, &path).map_err(|e| format!("MMIO export: {e}"))?
    }
    if let Some(path) = lighting_report {
        output::lighting(&bench, &path).map_err(|e| format!("LED report: {e}"))?;
    }
    if let Some(path) = pwm {
        output::pwm(&bench, &path).map_err(|e| format!("PWM export: {e}"))?
    }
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
    if let Some(path) = frame {
        let screen = bench
            .display
            .as_ref()
            .ok_or("no active scanout to export")?;
        output::screen(screen, &path).map_err(|e| format!("frame export: {e}"))?
    }
    if let Some(armed) = bench.debug.target() {
        return Err(format!(
            "INCONCLUSIVE: observation ended before reaching {armed}"
        ));
    }
    if bench.debug.hit().is_some() {
        println!("Debugger stopped at the requested boundary. Hardware equivalence unverified.");
    } else if !real {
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

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
