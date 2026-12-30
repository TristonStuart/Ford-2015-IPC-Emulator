//! Commands at the vehicle boundary. Values are in engineering units or
//! explicitly scaled integers. Unknown settings are errors, never ignored.
use super::Runtime;
use ipc_core::{Channel, Frame, Node};
use std::collections::VecDeque;
use vehicle::{Button, Vehicle};

#[derive(Default, Clone)]
pub(super) struct Wheel {
    queue: VecDeque<(Button, u64)>,
    end: u64,
    next: u64,
    held: bool,
}
impl Wheel {
    fn parse(key: &str) -> Result<Button, String> {
        Ok(match key {
            "up" => Button::Up,
            "down" => Button::Down,
            "right" => Button::Right,
            "left" => Button::Left,
            "ok" => Button::Ok,
            _ => return Err("unknown wheel key".into()),
        })
    }
    pub fn sample(&mut self, vehicle: &mut Vehicle, ms: u64) {
        if ms >= self.end && !self.held {
            vehicle.button = None;
        }
        if ms >= self.next
            && !self.held
            && let Some((button, length)) = self.queue.pop_front()
        {
            vehicle.button = Some(button);
            self.end = ms.saturating_add(length);
            // [ASSUMPTION HOST-01] Match the CLI tap and release profile.
            self.next = self
                .end
                .saturating_add(if matches!(button, Button::Up | Button::Down) {
                    220
                } else {
                    320
                });
        }
    }
}

fn switch(v: i32) -> Result<bool, String> {
    match v {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("expected switch value 0 or 1".into()),
    }
}
fn temperature(car: &mut Vehicle, name: &str, value: Option<i16>) -> Result<(), String> {
    match name {
        "head" => car.gauges.cylinder_head_c = value,
        "oil" => car.gauges.engine_oil_c = value,
        "trans" => car.gauges.transmission_c = value,
        _ => return Err("only head, oil and trans can follow coolant".into()),
    }
    Ok(())
}
fn set_signal(s: &mut Vehicle, name: &str, v: i32) -> Result<(), String> {
    let invalid = || format!("invalid {name} value");
    match name {
        "ignition" => s.ignition = switch(v)?,
        "dimmer" => {
            s.dimmer = v.try_into().map_err(|_| invalid())?;
            s.panel.mode = vehicle::PanelMode::Raw;
        }
        "dayLevel" if (1..=6).contains(&v) => s.panel.day = v as u8,
        "nightLevel" if (1..=12).contains(&v) => s.panel.night = v as u8,
        "holdDimmer" => s.hold_dimmer = switch(v)?,
        "quietAfter" if v >= -1 => s.quiet_after_ms = u32::try_from(v).ok(),
        "rpm" => s.rpm = v.try_into().map_err(|_| invalid())?,
        "ground" => s.abs.ground_speed = Some(v.try_into().map_err(|_| invalid())?),
        "speedStatus" => s.abs.speed_status = switch(v)?,
        "pedalStatus" => s.abs.pedal_status = switch(v)?,
        "speed" => s.speed_centi_kph = v.try_into().map_err(|_| invalid())?,
        "boost" if (-2068..=6123).contains(&v) => s.gauges.manifold_deci_kpa = v as i16,
        "oilLow" => s.gauges.oil_pressure_low = switch(v)?,
        "idleStatus" => {
            s.gauges.idle = match v {
                0 => vehicle::IdleStatus::Clear,
                1 => vehicle::IdleStatus::Countdown,
                2 => vehicle::IdleStatus::Stopped,
                _ => return Err(invalid()),
            }
        }
        "head" | "oil" | "trans" if (-60..=195).contains(&v) => {
            temperature(s, name, Some(v as i16))?
        }
        "coolant" => s.coolant_c = v.try_into().map_err(|_| invalid())?,
        "intake" => s.intake_c = v.try_into().map_err(|_| invalid())?,
        "afr" => s.afr_tenths = v.try_into().map_err(|_| invalid())?,
        "consumption" => s.consumption_tenths = v.try_into().map_err(|_| invalid())?,
        "lat" => s.lateral_centi_g = v.try_into().map_err(|_| invalid())?,
        "lon" => s.longitudinal_centi_g = v.try_into().map_err(|_| invalid())?,
        "turn" if (0..=3).contains(&v) => s.turn = v as u8,
        "selector" if (-1..=4).contains(&v) => s.selector = (v >= 0).then_some(v as u8),
        "pcm" => s.pcm_online = switch(v)?,
        "bcm" => s.bcm_online = switch(v)?,
        "abs" => s.abs_online = switch(v)?,
        "rcm" => s.rcm_online = switch(v)?,
        "sccm" => s.sccm_online = switch(v)?,
        "belt" => s.belt = switch(v)?,
        "hood" => s.hood = switch(v)?,
        "driver" => s.driver = switch(v)?,
        "passenger" => s.passenger = switch(v)?,
        "parking" => s.parking = switch(v)?,
        "high" => s.high_beam = switch(v)?,
        "fog" => s.fog = switch(v)?,
        "brake" => s.brake_warning = switch(v)?,
        "parkbrake" => s.park_brake = switch(v)?,
        "pedal" => s.pedal = switch(v)?,
        "airbag" => s.airbag_fault = switch(v)?,
        "absfault" => s.abs_fault = switch(v)?,
        "slip" => s.slip = switch(v)?,
        "stability" => s.stability_off = switch(v)?,
        "mil" => s.mil_fault = switch(v)?,
        "readiness" => s.incomplete = switch(v)?,
        "charging" => s.charging = switch(v)?,
        "lf" | "rf" | "lr" | "rr" => {
            let i = match name {
                "lf" => 0,
                "rf" => 1,
                "lr" => 2,
                _ => 3,
            };
            s.pressure_kpa[i] = v.try_into().map_err(|_| invalid())?;
        }
        _ => return Err(invalid()),
    }
    Ok(())
}
fn number(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| "expected unsigned integer".into())
}
impl Runtime {
    fn car(&mut self) -> Result<&mut Vehicle, String> {
        self.bench
            .vehicle
            .as_mut()
            .ok_or("no vehicle in this session".into())
    }
    fn start_ramp(
        &mut self,
        speed: &str,
        rpm: &str,
        duration: &str,
        brake: bool,
    ) -> Result<(), String> {
        let ms = self.bench.machine.cycles() / ipc_core::CYCLES_PER_MS;
        let car = self.car()?;
        if !car.ignition {
            return Err("turn on virtual ignition before a ramp".into());
        }
        let target = vehicle::RampTarget {
            speed_centi_kph: speed
                .parse()
                .map_err(|_| "expected target speed in hundredths of km/h")?,
            rpm: rpm.parse().map_err(|_| "expected target RPM")?,
            duration_ms: duration
                .parse()
                .map_err(|_| "expected positive duration in ms")?,
            brake,
        };
        car.start_ramp(ms, target);
        Ok(())
    }
    fn manual_signal(&mut self, name: &str, value: i32) -> Result<(), String> {
        let car = self.car()?;
        if car.ramp().is_some()
            && (matches!(name, "speed" | "rpm" | "lon" | "pedal")
                || name == "ignition" && value == 0)
        {
            // A malformed edit must not cancel the active drive.
            let mut updated = car.clone();
            updated.stop_ramp();
            set_signal(&mut updated, name, value)?;
            *car = updated;
            Ok(())
        } else {
            set_signal(car, name, value)
        }
    }
    pub(super) fn command(&mut self, parts: &[&str]) -> Result<bool, String> {
        match parts {
            ["set", "panelMode", mode] => {
                self.car()?.panel.mode = match *mode {
                    "auto" => vehicle::PanelMode::Auto,
                    "day" => vehicle::PanelMode::Day,
                    "night" => vehicle::PanelMode::Night,
                    "raw" => vehicle::PanelMode::Raw,
                    _ => return Err("expected panelMode auto, day, night or raw".into()),
                };
            }
            ["set", "ground", "auto"] => self.car()?.abs.ground_speed = None,
            ["set", name, "auto"] => temperature(self.car()?, name, None)?,
            ["set", name, v] => {
                self.manual_signal(name, v.parse().map_err(|_| "expected integer")?)?
            }
            ["ramp", "stop"] => self.car()?.stop_ramp(),
            ["ramp", speed, rpm, ms] => self.start_ramp(speed, rpm, ms, false)?,
            ["ramp", speed, rpm, ms, "brake"] => self.start_ramp(speed, rpm, ms, true)?,
            ["ramp", ..] => return Err("expected ramp SPEED RPM MS [brake] or ramp stop".into()),
            ["break", "off"] => self.bench.debug.arm(None),
            ["break", target] => self
                .bench
                .debug
                .arm(Some(target.parse::<debugger::Target>()?)),
            ["events", n] => {
                let depth = number(n)? as usize;
                if depth > super::EVENT_LIMIT {
                    return Err("sessions support up to 256 system events per reply".into());
                }
                self.bench.set_event_depth(depth);
            }
            ["history", n] => {
                let depth = number(n)?;
                // [OBSERVER DBG-01] Bound the interactive metadata only.
                // Longer CLI and library traces have no such packet limit.
                if depth as usize > super::HISTORY_LIMIT {
                    return Err("session history supports up to 4096 instruction positions".into());
                }
                self.bench.debug.set_depth(depth as usize);
            }
            [option @ ("ack" | "tx-fault"), n, v] => {
                let channel = match *n {
                    "0" => Channel::Can0,
                    "1" => Channel::Can1,
                    _ => return Err("expected wire 0 or 1".into()),
                };
                let enabled = match *v {
                    "0" => false,
                    "1" => true,
                    _ => return Err(format!("expected 0 or 1 for {option}")),
                };
                if *option == "ack" {
                    self.bench.machine.set_peer_ack(channel, enabled)
                } else {
                    self.bench.machine.set_tx_fault(channel, enabled)
                }
            }
            ["analog", n, v] => {
                let ch = number(n)?.try_into().map_err(|_| "invalid channel")?;
                let level = number(v)?.try_into().map_err(|_| "invalid level")?;
                if !self.bench.machine.drive_analog(ch, level) {
                    return Err("invalid analog input".into());
                }
            }
            ["tap", key] => self.wheel.queue.push_back((Wheel::parse(key)?, 160)),
            ["hold", key] => {
                let key = Wheel::parse(key)?;
                self.car()?.button = Some(key);
                self.wheel.held = true;
            }
            ["release"] => {
                self.car()?.button = None;
                self.wheel.held = false;
            }
            ["reset"] => {
                self.bench.debug.resume();
                self.bench.machine.functional_reset();
                self.bench.mycolor = None;
                self.bench.panel_code = None;
                self.bench.display = None;
                self.bench.first_lcd = None;
                self.bench.sample_events();
                self.failure = None;
            }
            ["send", bus, format, id, data] => {
                let bus = match *bus {
                    "0" => Channel::Can0,
                    "1" => Channel::Can1,
                    _ => return Err("invalid bus".into()),
                };
                let id = u32::from_str_radix(id, 16).map_err(|_| "invalid identifier")?;
                let extended = match *format {
                    "s" => false,
                    "x" => true,
                    _ => return Err("invalid identifier format".into()),
                };
                let frame = if let Some(dlc) = data.strip_prefix('R') {
                    Frame::remote(id, extended, dlc.parse().map_err(|_| "invalid DLC")?)
                } else {
                    let data = if *data == "-" { "" } else { *data };
                    if !data.is_ascii() || data.len() > 16 || data.len() % 2 != 0 {
                        return Err("invalid CAN bytes".into());
                    }
                    let bytes = (0..data.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&data[i..i + 2], 16))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| "invalid payload")?;
                    if extended {
                        Frame::extended(id, &bytes)
                    } else {
                        Frame::new(id.try_into().map_err(|_| "invalid ID")?, &bytes)
                    }
                }
                .map_err(|_| "invalid classic CAN frame")?;
                self.bench.machine.enqueue(bus, Node::Adapter, frame);
            }
            ["run", ms] => {
                self.advance(number(ms)?);
                return Ok(true);
            }
            ["step", count] => {
                if self.failure.is_none() {
                    let outcome = self.bench.run(u64::from(number(count)?), false);
                    if let Err(e) = outcome {
                        self.failure = Some(crate::execution_issue(e));
                    }
                }
                return Ok(true);
            }
            _ => return Err("unknown session command".into()),
        }
        Ok(false)
    }
}
