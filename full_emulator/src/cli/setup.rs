//! Construct a fresh unclocked bench. All file reads and simulated
//! endpoint configuration precede the first processor instruction.
use super::{Action, Channel, Environment, Options, Slot, Source};
use crate::{inputs, load};
use debugger::{AJ_SYMBOLS, Trace};
use full_emulator::{Bench, Pacing, synthetic};
use images::{Encoding, ImageSet};
use ipc_core::Machine;
use vehicle::Vehicle;

fn list_slots(images: &ImageSet) {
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

fn network(bench: &mut Bench, env: &Environment, led_pair: bool) -> Result<(), String> {
    let mut rates = env.rates.map(|rate| rate.unwrap_or(500_000));
    if let Some(path) = &env.recording {
        let log = load::recording(path, env.route)?;
        for bus in Channel::ALL {
            let i = bus as usize;
            if let Some(rate) = log.rate(bus) {
                if env.rates[i].is_none() {
                    rates[i] = rate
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
            if env.mix { "on" } else { "off" }
        );
        bench.generated_can = env.mix;
        bench.play(&log);
    }
    for (channel, hz) in Channel::ALL.into_iter().zip(rates) {
        let i = channel as usize;
        bench.machine.set_peer_ack(channel, !env.no_ack[i]);
        bench.machine.set_tx_fault(channel, env.tx_fault[i]);
        if !bench.machine.set_wire_rate(channel, hz) {
            return Err("invalid bus rate".into());
        }
    }
    if !env.silent {
        let mut car = Vehicle::default();
        if let Some(level) = env.dimmer {
            car.dimmer = level
        } else if led_pair {
            car.panel.mode = vehicle::PanelMode::Auto;
        }
        if let Some(policy) = env.key_off {
            car.quiet_after_ms = match policy {
                super::KeyOff::QuietAfter(ms) => Some(ms),
                super::KeyOff::StayActive => None,
            }
        }
        bench.vehicle = Some(car)
    }
    Ok(())
}

pub(super) fn prepare(opts: &Options) -> Result<Bench, String> {
    let hw = &opts.hardware;
    let run = &opts.run;
    let mut images = ImageSet::default();
    let mut formats = [""; 6];
    for input in &opts.sources {
        match input {
            Source::File {
                slot,
                path,
                as_built,
            } => {
                formats[slot.index()] = load::insert(&mut images, *slot, path, *as_built)?;
            }
            Source::GtExample => {
                let slot = Slot::Eeprom(Encoding::Logical);
                images
                    .put(slot, synthetic::GT_EEPROM)
                    .map_err(|e| e.to_string())?;
                formats[slot.index()] = "GT-example";
            }
        }
    }
    if opts.synthetic() {
        if opts.action == Action::Run {
            println!("Synthetic CPU and LCD self-test. No vehicle firmware loaded.")
        }
        images = synthetic::pattern();
    } else if matches!(opts.action, Action::Run | Action::Scenario(_)) {
        list_slots(&images)
    }

    let machine = Machine::with_clocks(&images, hw.boot(), hw.coverage, hw.clocks)
        .map_err(|e| e.to_string())?;
    let mut bench = Bench::new(machine);
    network(&mut bench, &opts.env, hw.led_pair)?;
    if let Some(us) = hw.eeprom_us {
        bench.machine.set_eeprom_cycle_us(us)
    }
    if opts.reports.chip_log.is_some() {
        bench.machine.trace_eeprom(true)
    }
    bench.machine.set_decode_cache(!hw.no_cache);
    bench.machine.set_timing(hw.timing);
    bench.machine.set_identity(hw.identity);
    for &(index, address) in &hw.fixtures {
        bench.machine.attach_i2c(index, address, [0; 256]);
        eprintln!("Model  [I2C-01] Synthetic register device on I2C{index} at {address:#04x}");
    }
    if hw.led_pair {
        if !bench.machine.attach_lighting() {
            return Err("LED pair needs both I2C1 addresses 0x60 and 0x61 free".into());
        }
        eprintln!("Model  [LED-03] PCA9952/55 lighting experiment on I2C1");
    }
    if opts.action == Action::Check {
        inputs::report(&images, &bench, &formats, hw.boot(), !opts.synthetic());
        return Ok(bench);
    }
    if run.boot_status {
        bench.observe_boot();
    }
    if run.regions {
        bench.regions = Some(Default::default())
    }
    bench.debug.arm(run.target);
    bench.debug.set_depth(run.history);
    bench.set_event_depth(run.events.unwrap_or_default());
    if run.trace_clocks {
        bench.observe_clock = Some(|tick, c| {
            println!(
                "Clock  {:>12} ticks   {:?}   {} Hz   {} transitions   ME_PS {:08x?}",
                tick, c.phase, c.system_hz, c.completed, c.peripheral_masks
            )
        });
    }

    if opts.reports.can.is_some() {
        bench.traffic = Some(Vec::new())
    }
    Ok(bench)
}
/// Interactive pipe clients own pacing and need clean protocol bytes
/// on stdout. Batch and scenario runs opt in after opening outputs.
pub(super) fn observation(bench: &mut Bench, opts: &Options) -> Result<(), String> {
    if opts.run.trace_aj {
        bench.trace = Some(Trace::new(AJ_SYMBOLS))
    }
    if let Some(rate) = opts.run.speed {
        bench.pacing = Pacing::paced(rate, 0)?
    }
    Ok(())
}
