use crate::{
    interrupts::Interrupts,
    registers::{PIT, Registers, STM},
};
use e200::Width;
pub(crate) struct Timers {
    due: [u64; 4],
    start: u64,
}
impl Default for Timers {
    fn default() -> Self {
        Self {
            due: [u64::MAX; 4],
            start: 0,
        }
    }
}
impl Timers {
    pub(crate) fn next(&self) -> u64 {
        *self.due.iter().min().unwrap()
    }
    pub(crate) fn read(&self, r: &Registers, a: u32, now: u64, raw: u32) -> u32 {
        if a == STM + 4 && r.word(STM) & 1 != 0 {
            let divider = (r.word(STM) >> 8 & 255) + 1;
            return raw.wrapping_add(((now - self.start) / u64::from(divider)) as u32);
        }
        if (PIT..PIT + 64).contains(&a) && a & 15 == 4 {
            let deadline = self.due[((a - PIT) / 16) as usize];
            if deadline == u64::MAX {
                return 0;
            }
            return deadline.saturating_sub(now + 1) as u32;
        }
        raw
    }
    pub(crate) fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        old: u32,
        now: u64,
    ) {
        if a == STM || a == STM + 4 {
            self.start = now
        }
        if a == PIT - 256 && v & 2 != 0 {
            self.due.fill(u64::MAX)
        }
        if !(PIT..PIT + 64).contains(&a) {
            return;
        }
        let i = ((a - PIT) / 16) as usize;
        match a & 15 {
            8 if v & 1 == 0 => self.due[i] = u64::MAX,
            8 if old & 1 == 0 => self.due[i] = now + u64::from(r.word(a - 8)) + 1,
            12 => {
                r.set(a, Width::Word, old & !v);
                if v & 1 != 0 {
                    irq.clear(59 + i as u16)
                }
            }
            _ => {}
        }
    }
    pub(crate) fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        for (i, deadline) in self.due.iter_mut().enumerate() {
            if *deadline <= now {
                let a = PIT + 16 * i as u32;
                let period = u64::from(r.word(a)) + 1;
                *deadline += ((now - *deadline) / period + 1) * period;
                r.put(a + 12, 1);
                if r.word(a + 8) & 2 != 0 {
                    irq.raise(59 + i as u16)
                }
            }
        }
    }
}
