//! LCD64F6B is the segment driver. It cannot produce a DCU color frame.
//! PXD10RM chapter 22, tables 22-6 and 22-27.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xffe74000;
const ENABLE: u32 = 1 << 31;
const EXTERNAL: u32 = 1 << 29;
const IRQ: u32 = 1 << 17;
const END: u32 = 1 << 16;
const NEVER: u64 = u64::MAX;
pub(super) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word && a & 3 == 0 && a >= BASE && matches!(a - BASE, 0 | 4 | 8 | 16 | 20 | 32..=92)
}
#[derive(Clone)]
pub(super) struct SegmentLcd {
    pub next: u64,
}
impl Default for SegmentLcd {
    fn default() -> Self {
        Self { next: NEVER }
    }
}
fn period(r: &Registers) -> u64 {
    let divide = (r.word(BASE + 4) >> 24) & 15;
    (480u64 << divide) * (1 + u64::from((r.word(BASE) >> 8) & 255))
}
fn sync(r: &Registers, irq: &mut Interrupts) {
    if r.word(BASE) & (IRQ | END) == IRQ | END {
        irq.raise(199)
    } else {
        irq.clear(199)
    }
}
impl SegmentLcd {
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        sys: u64,
    ) -> bool {
        let old = r.word(BASE);
        // [MODEL SEG-01] Time EOF on the system-clock path. Segment RAM
        // is logical only, no voltage, bias, remapping or glass simulation.
        match a - BASE {
            0 => {
                if v & ENABLE != 0 && v & EXTERNAL != 0 {
                    return false;
                }
                let mut next = (v & 0xfffe_ff27) | (old & END & !v);
                if old & ENABLE != 0 {
                    let fixed = 0x7f04_0027;
                    next = (next & !fixed) | (old & fixed);
                }
                r.put(BASE, next);
                if next & ENABLE == 0 {
                    self.next = NEVER;
                } else if old & ENABLE == 0 {
                    self.next = sys.saturating_add(period(r));
                }
                sync(r, irq);
            }
            4 => {
                if old & ENABLE == 0 {
                    r.put(a, v & 0x0f00_0000)
                }
            }
            8 => r.put(a, v & 0x87ff0000),
            16 | 20 => r.put(a, v),
            _ => r.put(a, v & 0x3f3f_3f3f),
        }
        true
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        if self.next > now || self.next == NEVER {
            return;
        }
        r.put(BASE, r.word(BASE) | END);
        sync(r, irq);
        let interval = period(r);
        self.next = now.saturating_add(interval - (now - self.next) % interval);
    }
}
