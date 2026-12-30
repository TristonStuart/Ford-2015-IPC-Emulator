use crate::registers::Registers;
use e200::Width;

const BASE: u32 = 0xffe61000;
#[derive(Default)]
pub(crate) struct Stepper {
    blank: [u64; 6],
    end: [u64; 6],
}
impl Stepper {
    pub(crate) fn write(&mut self, r: &mut Registers, a: u32, v: u32, old: u32, now: u64) {
        let i = ((a - BASE) / 2048) as usize;
        match a & 2047 {
            2 => r.set(a, Width::Half, (old & 0xc100 & !v) | (v & 0xc1)),
            0 => {
                r.set(a, Width::Half, v & 0x7f9f);
                if v & 0x8100 == 0x8100 {
                    let prescale = r.half(a + 12);
                    self.blank[i] = now + u64::from(r.half(a + 8)) * (8 << ((prescale >> 12) & 7));
                    self.end[i] =
                        self.blank[i] + u64::from(r.half(a + 10)) * (8 << ((prescale >> 8) & 7));
                } else if v & 256 == 0 {
                    self.blank[i] = 0;
                    self.end[i] = 0
                }
            }
            _ => {}
        }
    }
    pub(crate) fn status(&mut self, r: &mut Registers, a: u32, now: u64) -> u32 {
        let i = ((a - BASE) / 2048) as usize;
        let base = a & !2047;
        if self.blank[i] != 0 && now >= self.blank[i] {
            self.blank[i] = 0;
            r.set(base + 2, Width::Half, r.half(base + 2) | 0x8000)
        }
        if self.end[i] != 0 && now >= self.end[i] {
            // [ASSUMPTION MOTOR-01] Stationary shaft during the detection pulse.
            self.end[i] = 0;
            r.set(base + 4, Width::Half, 0);
            r.set(base + 2, Width::Half, r.half(base + 2) | 0x4000)
        }
        r.half(a)
            | if a != base {
                0
            } else if self.blank[i] != 0 {
                64
            } else if self.end[i] != 0 {
                32
            } else {
                0
            }
    }
}
