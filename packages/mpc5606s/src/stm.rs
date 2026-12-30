//! System Timer Module, PXD10RM §39.4. All times here are SYSCLK edges.
//! A match is scheduled in source cycles, so it survives a change in Hz.
use crate::{
    interrupts::Interrupts,
    registers::{Registers, STM},
};
use e200::Width;
const COUNT: u32 = STM + 4;
const FIRST: u32 = STM + 16;
const ENABLE: u32 = 1;
const NEVER: u64 = u64::MAX;

pub(super) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word
        && (a == STM
            || a == COUNT
            || (FIRST..STM + 0x50).contains(&a) && matches!(a & 15, 0 | 4 | 8))
}
#[derive(Clone)]
pub(super) struct SystemTimer {
    start: u64,
    due: [u64; 4],
}
impl Default for SystemTimer {
    fn default() -> Self {
        Self {
            start: 0,
            due: [NEVER; 4],
        }
    }
}
fn divisor(control: u32) -> u64 {
    u64::from((control >> 8) & 255) + 1
}
impl SystemTimer {
    pub(super) fn next(&self) -> u64 {
        *self.due.iter().min().unwrap()
    }
    pub(super) fn count(&self, r: &Registers, now: u64) -> u32 {
        let control = r.word(STM);
        let cycles = if control & ENABLE == 0 {
            0
        } else {
            now.saturating_sub(self.start) / divisor(control)
        };
        r.word(COUNT).wrapping_add(cycles as u32)
    }
    fn schedule(&mut self, r: &Registers, now: u64) {
        let control = r.word(STM);
        let count = self.count(r, now);
        let period = divisor(control);
        let edge = now - now.saturating_sub(self.start) % period;
        for (i, deadline) in self.due.iter_mut().enumerate() {
            let ch = FIRST + 16 * i as u32;
            *deadline =
                if control & ENABLE == 0 || r.word(ch) & ENABLE == 0 || r.word(ch + 4) & 1 != 0 {
                    NEVER
                } else {
                    // [MODEL STM-01] Match on an increment. Programming a compare
                    // equal to the current count waits for the next wrap. A write
                    // to CNT, TEN or CPS starts a fresh prescaler interval.
                    let delta = r.word(ch + 8).wrapping_sub(count);
                    let distance = if delta == 0 {
                        1u64 << 32
                    } else {
                        u64::from(delta)
                    };
                    edge.saturating_add(distance * period)
                };
        }
    }
    pub(super) fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
    ) {
        match a {
            STM => {
                if (v ^ r.word(STM)) & 0xff01 != 0 {
                    r.put(COUNT, self.count(r, now));
                    self.start = now;
                }
                r.put(STM, v & 0xff03);
            }
            COUNT => {
                r.put(COUNT, v);
                self.start = now;
            }
            _ => match a & 15 {
                0 => r.put(a, v & ENABLE),
                4 => {
                    if v & 1 != 0 {
                        r.put(a, 0);
                        irq.clear(30 + ((a - FIRST) / 16) as u16);
                    }
                }
                8 => r.put(a, v),
                _ => unreachable!(),
            },
        }
        self.schedule(r, now)
    }
    pub(super) fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        for (i, due) in self.due.iter_mut().enumerate() {
            if *due != NEVER && *due <= now {
                r.put(FIRST + 16 * i as u32 + 4, 1);
                irq.raise(30 + i as u16);
                *due = NEVER;
            }
        }
    }
}
