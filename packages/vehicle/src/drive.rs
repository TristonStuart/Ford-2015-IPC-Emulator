//! Deterministic driver inputs on the vehicle timeline. No IPC state,
//! menu knowledge, host clock or graphics are involved.
use crate::Vehicle;
use std::num::NonZeroU32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RampTarget {
    pub speed_centi_kph: u16,
    pub rpm: u16,
    pub duration_ms: NonZeroU32,
    /// Apply the pedal for this segment. Release restores the previous input.
    pub brake: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Ramp {
    start_ms: u64,
    speed: u16,
    rpm: u16,
    prior_pedal: bool,
    prior_accel: i16,
    target: RampTarget,
}

impl Ramp {
    pub fn target(self) -> RampTarget {
        self.target
    }
    pub fn remaining_ms(self, ms: u64) -> u32 {
        u64::from(self.target.duration_ms.get()).saturating_sub(ms.saturating_sub(self.start_ms))
            as u32
    }
    fn interpolate(self, ms: u64, from: u16, to: u16) -> u16 {
        let d = u64::from(self.target.duration_ms.get());
        let left = u64::from(self.remaining_ms(ms));
        ((u64::from(from) * left + u64::from(to) * (d - left) + d / 2) / d) as u16
    }
    /// [ASSUMPTION VEH-11] A constant change in road speed, 9.80665
    /// m/s² per g and independent linear RPM. No gear or tire model.
    /// One centi-km/h equals 1/360 m/s. Return hundredths of a g.
    fn acceleration(self) -> i16 {
        let delta = i64::from(self.target.speed_centi_kph) - i64::from(self.speed);
        let d = 360 * 980_665 * i64::from(self.target.duration_ms.get());
        let mag = (delta.abs() * 10_000_000_000 + d / 2) / d;
        (mag * delta.signum()).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
    }
    /// Integral in (hundredths of km/h) * ms. Round only cumulative
    /// positions, so segmenting one run cannot change wheel counts.
    fn distance(self, ms: u64) -> u128 {
        let elapsed = u128::from(ms.saturating_sub(self.start_ms));
        let duration = u128::from(self.target.duration_ms.get());
        let t = elapsed.min(duration);
        let start = u128::from(self.speed);
        let end = u128::from(self.target.speed_centi_kph);
        let area = t * (start * (2 * duration - t) + end * t);
        (area + duration) / (2 * duration) + end * (elapsed - t)
    }
    fn release(self, v: &mut Vehicle) {
        v.pedal = self.prior_pedal;
        v.longitudinal_centi_g = self.prior_accel;
    }
}

impl Vehicle {
    /// Start or replace a segment at the current modeled millisecond.
    /// The endpoint is held after completion. The original pedal and
    /// longitudinal sensor inputs are restored at that same boundary.
    pub fn start_ramp(&mut self, ms: u64, target: RampTarget) {
        self.advance(ms);
        self.stop_ramp();
        let ramp = Ramp {
            start_ms: ms,
            speed: self.speed_centi_kph,
            rpm: self.rpm,
            prior_pedal: self.pedal,
            prior_accel: self.longitudinal_centi_g,
            target,
        };
        self.network.ramp = Some(ramp);
        self.sample_ramp(ms);
    }
    pub fn ramp(&self) -> Option<Ramp> {
        self.network.ramp
    }
    /// Hold current RPM and speed, relinquish temporary inputs.
    pub fn stop_ramp(&mut self) {
        if let Some(r) = self.network.ramp.take() {
            r.release(self)
        }
    }
    pub(super) fn sample_ramp(&mut self, ms: u64) -> Option<u128> {
        let r = self.ramp()?;
        if !self.ignition {
            self.stop_ramp();
            return None;
        }
        let last = self.network.last_ms.unwrap_or(ms);
        self.speed_centi_kph = r.interpolate(ms, r.speed, r.target.speed_centi_kph);
        self.rpm = r.interpolate(ms, r.rpm, r.target.rpm);
        if r.remaining_ms(ms) == 0 {
            self.stop_ramp();
        } else {
            self.longitudinal_centi_g = r.acceleration();
            self.pedal = r.prior_pedal || r.target.brake;
        }
        Some(r.distance(ms).saturating_sub(r.distance(last)))
    }
}
