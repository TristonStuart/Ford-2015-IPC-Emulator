//! Stepper motor controller. PXD10RM chapter 35. Pair loads are coherent:
//! writing an odd duty register arms the pair for the next PWM boundary.
//! The motor observer sees the output vectors and has no firmware access.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xffe60000;
const PWM: u32 = BASE + 0x10;
const DUTY: u32 = BASE + 0x20;
const NEVER: u64 = u64::MAX;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motor {
    pub coils: [i16; 2],
    pub energized: bool,
    pub phase: Option<u16>,
    pub position: i64,
    pub peak: i64,
    pub updates: u64,
    pub travel: u64,
}
impl Motor {
    // [MODEL MOTOR-02] Ideal two-phase rotor at a lower stop. One turn of
    // the field is 512 reporting units. Take the shorter signed displacement
    // between paired samples. A disconnected winding is not a rotation.
    fn apply(&mut self, coils: [i16; 2], both: bool) {
        self.coils = coils;
        self.energized = both && coils != [0, 0];
        if !self.energized {
            return;
        }
        self.updates += 1;
        let angle = f64::from(coils[1]).atan2(f64::from(coils[0]));
        let phase = (angle * 512.0 / std::f64::consts::TAU).round() as i32 & 511;
        if let Some(last) = self.phase {
            let change = (phase - i32::from(last) + 256).rem_euclid(512) - 256;
            let new = (self.position + i64::from(change)).max(0);
            self.travel += new.abs_diff(self.position);
            self.position = new;
            self.peak = self.peak.max(new);
        }
        self.phase = Some(phase as u16);
    }
}
#[derive(Clone)]
pub(super) struct Driver {
    pub motors: [Motor; 6],
    next: u64,
    pending: u8,
    period: u64,
}
impl Default for Driver {
    fn default() -> Self {
        Self {
            motors: Default::default(),
            next: NEVER,
            pending: 0,
            period: 0,
        }
    }
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    use Width::*;
    matches!((a-BASE,w),(0|1|0x10..=0x1b|0x40|0x44..=0x46|0x48..=0x4a|0x4c..=0x4e,Byte)|(2,Half))
        || (DUTY..DUTY + 24).contains(&a) && matches!(w, Half | Word) && a.is_multiple_of(w as u32)
}
fn scalar(value: u32, limit: u32) -> i16 {
    let amplitude = (value & 0x7ff).min(limit) as i16;
    if value & 0x8000 != 0 {
        -amplitude
    } else {
        amplitude
    }
}
impl Driver {
    /// [ASSUMPTION MOTOR-05] The rotor is outside the reset domain.
    /// Release the bridge without erasing the needle's mechanical angle
    /// or its last electrical phase. No coast or spring return yet.
    pub fn release(&mut self) {
        for motor in &mut self.motors {
            motor.apply([0, 0], false)
        }
    }
    pub fn deadline(&self) -> u64 {
        self.next
    }
    fn sync(r: &Registers, irq: &mut Interrupts) {
        if r.read(BASE, Width::Byte) & r.read(BASE + 1, Width::Byte) & 1 != 0 {
            irq.raise(192)
        } else {
            irq.clear(192)
        }
    }
    fn duration(r: &Registers) -> u64 {
        // [MODEL MOTOR-03] Peripheral set 1 modeled at SYSCLK. The period
        // and prescale are latched on overflow. No current ripple or dither.
        let scale = (r.read(BASE, Width::Byte) >> 5) & 3;
        u64::from(r.half(BASE + 2)) << scale
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) {
        match a - BASE {
            0 => r.set(a, w, (v & 0x64) | (r.read(a, w) & 1 & !v)),
            1 => r.set(a, w, v & 0x81),
            2 => {
                r.set(a, w, v & 0x7ff);
                let period = Self::duration(r);
                if period == 0 {
                    self.next = NEVER;
                    self.pending = 0;
                    self.period = 0;
                    for motor in &mut self.motors {
                        motor.apply([0, 0], false)
                    }
                } else if self.period == 0 {
                    self.period = period;
                    self.next = now.saturating_add(period);
                }
            }
            0x10..=0x1b => {
                r.set(a, w, v & 0xf3);
                if v & 0x30 == 0 {
                    self.pending |= 1 << ((a - PWM) / 2);
                }
            }
            0x20..=0x37 => {
                let first = a & !3;
                let idx = (first - DUTY) / 4;
                for i in 0..(w as u32 / 2) {
                    let x = v >> (8 * w as u32 - 16 * (i + 1));
                    let sign = if x & 0x8000 != 0 { 0xf800 } else { 0 };
                    r.set(a + i * 2, Width::Half, sign | (x & 2047));
                }
                if (a + w as u32) & 3 == 0 {
                    self.pending |= 1 << idx;
                }
            }
            // [UNIMPLEMENTED MOTOR-04] Short-circuit configuration
            // readback and W1C flags only. No electrical faults generated.
            0x4c..=0x4e => r.set(a, w, r.read(a, w) & !v),
            _ => r.set(a, w, v),
        }
        if a < BASE + 2 {
            Self::sync(r, irq)
        }
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        if self.next > now || self.next == NEVER {
            return;
        }
        r.set(BASE, Width::Byte, r.read(BASE, Width::Byte) | 1);
        Self::sync(r, irq);
        self.period = Self::duration(r);
        self.next = now.saturating_add(self.period - (now - self.next) % self.period);
        while self.pending != 0 {
            let i = self.pending.trailing_zeros();
            self.pending &= self.pending - 1;
            let controls = r.half(PWM + 2 * i);
            let enabled = |x: u32| x & 0xc0 == 0xc0 && x & 0x30 != 0;
            let both = enabled(controls >> 8) && enabled(controls);
            let period = r.half(BASE + 2);
            let pair = r.word(DUTY + 4 * i);
            self.motors[i as usize].apply([scalar(pair >> 16, period), scalar(pair, period)], both);
        }
    }
}
