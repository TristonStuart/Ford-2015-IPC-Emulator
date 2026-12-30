//! Stall detector. Blanking and integration advance without guest polling.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xffe61000;
const NEVER: u64 = u64::MAX;

#[derive(Clone, Copy)]
struct Sequence {
    blank: u64,
    end: u64,
    blank_div: u64,
    end_div: u64,
}
const IDLE: Sequence = Sequence {
    blank: NEVER,
    end: NEVER,
    blank_div: 1,
    end_div: 1,
};
#[derive(Clone)]
pub(crate) struct Stepper {
    channels: [Sequence; 6],
    next: u64,
}
impl Default for Stepper {
    fn default() -> Self {
        Self {
            channels: [IDLE; 6],
            next: NEVER,
        }
    }
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    (BASE..BASE + 6 * 2048).contains(&a) && w == Width::Half && a & 1 == 0 && a & 2047 <= 12
}
impl Stepper {
    pub fn deadline(&self) -> u64 {
        self.next
    }
    fn sync(r: &Registers, irq: &mut Interrupts, i: usize) {
        let bits = r.half(BASE + i as u32 * 2048 + 2);
        if bits & (bits >> 8) & 0xc1 != 0 {
            irq.raise(193 + i as u16)
        } else {
            irq.clear(193 + i as u16)
        }
    }
    pub fn write(&mut self, r: &mut Registers, irq: &mut Interrupts, a: u32, v: u32, now: u64) {
        let i = ((a - BASE) / 2048) as usize;
        let ch = &mut self.channels[i];
        match a & 2047 {
            0 => {
                r.set(a, Width::Half, v & 0x7f03);
                if v & 0x8100 == 0x8100 {
                    let prescale = r.half(a + 12);
                    ch.blank_div = 8 << ((prescale >> 12) & 7);
                    ch.end_div = 8 << ((prescale >> 8) & 7);
                    let b = now + u64::from(r.half(a + 8)) * ch.blank_div;
                    ch.blank = if b > now { b } else { NEVER };
                    ch.end = b + u64::from(r.half(a + 10)) * ch.end_div;
                } else if v & 256 == 0 {
                    *ch = IDLE;
                }
            }
            2 => {
                r.set(a, Width::Half, (r.half(a) & 0xc100 & !v) | (v & 0xc1));
                Self::sync(r, irq, i);
            }
            4 | 6 => {}
            _ => r.set(a, Width::Half, v),
        }
        self.next = self
            .channels
            .iter()
            .map(|ch| ch.blank.min(ch.end))
            .min()
            .unwrap();
    }
    pub fn read(&self, r: &Registers, a: u32, now: u64) -> u32 {
        let ch = self.channels[((a - BASE) / 2048) as usize];
        let (remaining, scale, flag) = if ch.blank != NEVER {
            (ch.blank, ch.blank_div, 64)
        } else if ch.end != NEVER {
            (ch.end, ch.end_div, 32)
        } else {
            (0, 1, 0)
        };
        match a & 2047 {
            0 => r.half(a) | flag,
            6 => remaining.saturating_sub(now).div_ceil(scale) as u32,
            _ => r.half(a),
        }
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        if self.next > now || self.next == NEVER {
            return;
        }
        self.next = NEVER;
        for (i, ch) in self.channels.iter_mut().enumerate() {
            let p = BASE + 2048 * i as u32;
            if ch.blank <= now {
                ch.blank = NEVER;
                r.set(p + 2, Width::Half, r.half(p + 2) | 0x8000);
                Self::sync(r, irq, i);
            }
            if ch.end <= now {
                // [ASSUMPTION MOTOR-01] Stationary shaft at the physical
                // stop during measurement. No back EMF integration yet.
                *ch = IDLE;
                r.set(p + 4, Width::Half, 0);
                r.set(p + 2, Width::Half, r.half(p + 2) | 0x4000);
                Self::sync(r, irq, i);
            }
            self.next = self.next.min(ch.blank).min(ch.end);
        }
    }
}
