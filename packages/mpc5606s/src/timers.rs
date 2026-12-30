//! Periodic interrupt timers, PXD10RM ch. 27. All timestamps in SYSCLK edges.
use crate::{
    interrupts::Interrupts,
    registers::{PIT, Registers},
};
use e200::Width;
pub(super) const CONTROL: u32 = PIT - 256;
const DISABLE: u32 = 2;
const NEVER: u64 = u64::MAX;
// Table 21-10 assigns channel 3 separately. Vector 62 belongs to ADC0.
const VECTORS: [u16; 4] = [59, 60, 61, 127];
pub(super) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word && a & 3 == 0 && (a == CONTROL || (PIT..PIT + 64).contains(&a))
}
#[derive(Clone)]
pub(crate) struct Timers {
    due: [u64; 4],
    remaining: [u64; 4],
}
impl Default for Timers {
    fn default() -> Self {
        Self {
            due: [NEVER; 4],
            remaining: [0; 4],
        }
    }
}
fn sync(r: &Registers, irq: &mut Interrupts, i: usize) {
    let ch = PIT + 16 * i as u32;
    if r.word(ch + 8) & 2 != 0 && r.word(ch + 12) & 1 != 0 {
        irq.raise(VECTORS[i])
    } else {
        irq.clear(VECTORS[i])
    }
}
impl Timers {
    pub(crate) fn channel_deadline(&self, channel: usize) -> u64 {
        self.due[channel]
    }
    pub(crate) fn next(&self) -> u64 {
        *self.due.iter().min().unwrap()
    }
    pub(crate) fn read(&self, r: &Registers, a: u32, now: u64) -> u32 {
        if a == CONTROL || a & 15 != 4 {
            return r.word(a);
        }
        let i = ((a - PIT) / 16) as usize;
        let cycles = if self.due[i] == NEVER {
            self.remaining[i]
        } else {
            self.due[i].saturating_sub(now)
        };
        cycles.saturating_sub(1) as u32
    }
    fn gate(&mut self, now: u64, disable: bool) {
        // [MODEL PIT-01] Freeze outstanding intervals at module clock
        // disable, then resume with the same number of source cycles.
        for (due, left) in self.due.iter_mut().zip(&mut self.remaining) {
            if disable && *due != NEVER {
                *left = due.saturating_sub(now);
                *due = NEVER;
            } else if !disable && *left != 0 {
                *due = now.saturating_add(*left);
                *left = 0;
            }
        }
    }
    pub(crate) fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
    ) {
        if a == CONTROL {
            if (r.word(CONTROL) ^ v) & DISABLE != 0 {
                self.gate(now, v & DISABLE != 0)
            }
            r.put(CONTROL, v & 3);
            return;
        }
        let i = ((a - PIT) / 16) as usize;
        match a & 15 {
            0 => r.put(a, v),
            4 => {} // CVAL is read-only.
            8 => {
                if v & 1 == 0 {
                    self.due[i] = NEVER;
                    self.remaining[i] = 0;
                } else if r.word(a) & 1 == 0 {
                    let period = u64::from(r.word(a - 8)) + 1;
                    if r.word(CONTROL) & DISABLE != 0 {
                        self.remaining[i] = period;
                    } else {
                        self.due[i] = now.saturating_add(period);
                    }
                }
                r.put(a, v & 3);
                sync(r, irq, i);
            }
            12 => {
                r.put(a, r.word(a) & !v);
                sync(r, irq, i);
            }
            _ => unreachable!(),
        }
    }
    pub(crate) fn advance(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        now: u64,
    ) -> [u64; 4] {
        let mut pulses = [NEVER; 4];
        for (i, deadline) in self.due.iter_mut().enumerate() {
            if *deadline != NEVER && *deadline <= now {
                pulses[i] = *deadline;
                let a = PIT + 16 * i as u32;
                let period = u64::from(r.word(a)) + 1;
                *deadline = now.saturating_add(period - (now - *deadline) % period);
                r.put(a + 12, 1);
                sync(r, irq, i)
            }
        }
        pulses
    }
}
