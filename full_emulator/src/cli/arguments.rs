//! Parse arguments without opening files. Path arguments remain
//! native OS strings. Only switches and numeric values require UTF-8.
use super::{Action, Button, Channel, Coverage, Options, OsString, PathBuf, Slot, Source, Timing};
use images::Encoding;
use ipc_core::Identity;
use std::num::NonZeroU32;

fn input_slot(flag: &str) -> Option<Slot> {
    Some(match flag {
        "--pbl" => Slot::Pbl,
        "--exe" => Slot::Application,
        "--data" => Slot::Graphics,
        "--dflash" => Slot::DataFlash,
        "--boot-rom" => Slot::BootRom,
        "--eeprom-logical" => Slot::Eeprom(Encoding::Logical),
        "--as-built" | "--eeprom-physical" => Slot::Eeprom(Encoding::Physical),
        _ => return None,
    })
}
fn button(key: &str) -> Result<Button, &'static str> {
    match key {
        "up" => Ok(Button::Up),
        "down" => Ok(Button::Down),
        "left" => Ok(Button::Left),
        "right" => Ok(Button::Right),
        "ok" => Ok(Button::Ok),
        _ => Err("expected up, down, left, right or ok"),
    }
}
fn identity(id: &mut Identity, flag: &str, text: &str) -> Result<(), String> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if digits.is_empty() || digits.len() > 8 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("expected a hexadecimal value for {flag}"));
    }
    let value = u32::from_str_radix(digits, 16).map_err(|_| format!("invalid {flag}"))?;
    match flag {
        "--pir" => id.core = value.try_into().map_err(|_| "--pir must fit one byte")?,
        "--pvr" => id.processor_version = Some(value),
        _ => id.system_version = Some(value),
    }
    Ok(())
}
fn fixture(text: &str) -> Result<(usize, u8), &'static str> {
    let (port, id) = text.split_once(':').ok_or("expected bus:hex_address")?;
    let index = port
        .parse::<usize>()
        .ok()
        .filter(|i| *i < 4)
        .ok_or("expected I2C port 0 to 3")?;
    let address = u8::from_str_radix(id.trim_start_matches("0x"), 16)
        .ok()
        .filter(|v| *v < 128)
        .ok_or("expected a 7-bit I2C address in hex")?;
    Ok((index, address))
}
fn choose(action: &mut Action, request: Action) -> Result<(), String> {
    match (&*action, &request) {
        (Action::Run, _) => *action = request,
        (Action::Scenario(_), Action::Scenario(_)) => return Err("use one --scenario".into()),
        (a, b) if a == b => {}
        (Action::Check, _) | (_, Action::Check) => {
            return Err("use --check-inputs separately from --session and --scenario".into());
        }
        _ => return Err("choose --session or --scenario".into()),
    }
    Ok(())
}

pub(super) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Options>, String> {
    let mut result = Options::default();
    let Options {
        action,
        hardware: hw,
        env,
        run,
        reports: out,
        sources,
    } = &mut result;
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
        if let Some(slot) = input_slot(flag) {
            sources.push(Source::File {
                slot,
                path: value()?.into(),
                as_built: flag == "--as-built",
            });
            continue;
        }
        match flag {
            "--help" | "-h" => return Ok(None),
            "--eeprom-example" => {
                if value()? != "gt" {
                    return Err("expected --eeprom-example gt".into());
                }
                sources.push(Source::GtExample);
            }
            "--check-inputs" => choose(action, Action::Check)?,
            "--session" => choose(action, Action::Session)?,
            "--scenario" => choose(action, Action::Scenario(value()?.into()))?,
            "--artifacts" => {
                if out.artifacts.replace(value()?.into()).is_some() {
                    return Err("use one --artifacts directory".into());
                }
            }
            "--application-only" => hw.application_only = true,
            "--pir" | "--pvr" | "--svr" => identity(&mut hw.identity, flag, &number()?)?,
            "--led-pair" => hw.led_pair = true,
            "--i2c-device" => {
                let (index, address) = fixture(&number()?)?;
                if !hw.fixtures.insert((index, address)) {
                    return Err(format!("duplicate device at I2C{index}/{address:#04x}"));
                }
            }
            "--compat" | "--assume-unused-writes" => {
                if hw.coverage != Coverage::Strict {
                    return Err("select only one coverage mode".into());
                }
                hw.coverage = if flag == "--compat" {
                    Coverage::Compatibility
                } else {
                    Coverage::AssumeUnusedWrites
                };
            }
            "--crystal-hz" => {
                hw.clocks.crystal_hz =
                    NonZeroU32::new(number()?.parse().map_err(|_| "invalid crystal frequency")?)
            }
            "--pll-lock-us" => {
                hw.clocks.lock_us = number()?.parse().map_err(|_| "invalid lock interval")?
            }
            "--eeprom-cycle-us" => {
                hw.eeprom_us = Some(
                    number()?
                        .parse()
                        .map_err(|_| "expected an EEPROM cycle in microseconds")?,
                )
            }
            "--timing" => {
                hw.timing = match number()?.as_str() {
                    "fixed" => Timing::Fixed,
                    "core" => Timing::Core,
                    "board" => Timing::Board,
                    _ => return Err("expected fixed, core or board timing".into()),
                }
            }
            "--no-decode-cache" => hw.no_cache = true,
            "--dimmer" => {
                env.dimmer = Some(
                    number()?
                        .parse()
                        .map_err(|_| "expected an illumination byte from 0 to 255")?,
                )
            }
            "--silent" => env.silent = true,
            "--quiet-after-ms" => {
                let ms = number()?;
                env.key_off = Some(if ms == "never" {
                    super::KeyOff::StayActive
                } else {
                    super::KeyOff::QuietAfter(
                        ms.parse()
                            .map_err(|_| "expected a nonnegative delay in ms or never")?,
                    )
                });
            }
            "--replay-can" => {
                if env.recording.is_some() {
                    return Err("supply one recording per session".into());
                }
                env.recording = Some(PathBuf::from(value()?))
            }
            "--mix-vehicle" => env.mix = true,
            "--replay-on" => {
                env.route = Some(match number()?.as_str() {
                    "0" => Channel::Can0,
                    "1" => Channel::Can1,
                    _ => return Err("expected replay wire 0 or 1".into()),
                })
            }
            "--no-ack" | "--tx-fault" => {
                let bus = match number()?.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err("expected wire 0 or 1".into()),
                };
                if flag == "--tx-fault" {
                    env.tx_fault[bus] = true
                } else {
                    env.no_ack[bus] = true
                }
            }
            "--can0-rate" | "--can1-rate" => {
                let n = usize::from(flag == "--can1-rate");
                env.rates[n] = Some(number()?.parse().map_err(|_| "invalid bus rate")?)
            }
            "--trace-clocks" => run.trace_clocks = true,
            "--trace-aj" => run.trace_aj = true,
            "--boot-status" => run.boot_status = true,
            "--trace-regions" => run.regions = true,
            "--until-screen" => run.until_screen = true,
            "--steps" => run.steps = Some(number()?.parse().map_err(|_| "invalid step count")?),
            "--run-ms" => run.duration = Some(number()?.parse().map_err(|_| "invalid duration")?),
            "--idle-ms" => run.idle = number()?.parse().map_err(|_| "invalid duration")?,
            "--speed" => run.speed = Some(number()?.parse().map_err(|_| "invalid speed")?),
            "--keys" => {
                for key in number()?.split(',') {
                    run.keys.push(button(key)?)
                }
            }
            "--break" => {
                if run.target.is_some() {
                    return Err("specify one stop condition".into());
                }
                run.target = Some(number()?.parse()?)
            }
            "--event-report" => out.events = Some(value()?.into()),
            "--events" => {
                run.events = Some(
                    number()?
                        .parse()
                        .map_err(|_| "expected an unsigned event depth")?,
                )
            }
            "--history" => {
                run.history = number()?
                    .parse()
                    .map_err(|_| "expected an unsigned history depth")?
            }
            "--lighting-report" => out.lighting = Some(value()?.into()),
            "--frame" => out.frame = Some(value()?.into()),
            "--can-report" => out.can = Some(value()?.into()),
            "--eeprom-report" => out.chip_log = Some(value()?.into()),
            "--pwm-report" => out.pwm = Some(value()?.into()),
            "--mmio-report" => out.mmio = Some(value()?.into()),
            "--save-logical" | "--save-physical" => {
                let fmt = if flag == "--save-logical" {
                    Encoding::Logical
                } else {
                    Encoding::Physical
                };
                out.chip.push((fmt, value()?.into()))
            }
            "--save-dflash" => {
                if out.data.replace(value()?.into()).is_some() {
                    return Err("supply one data flash output path".into());
                }
            }
            _ => return Err(format!("Unknown option {flag}. Use --help.")),
        }
    }
    Ok(Some(result))
}
