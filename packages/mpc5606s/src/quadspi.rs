//! Serial flash controller. The status and command FIFO are distinct from
//! ordinary graphics reads through the AHB window. PXD10RM chapter 30.
use crate::{
    REFERENCE_HZ,
    clocks::{ClockConfig, PLL1},
    interrupts::Interrupts,
    registers::{CGM, Registers},
};
use e200::Width;
use std::sync::Arc;
pub(super) const BASE: u32 = 0xfffa8000;
pub const RX_WINDOW: u32 = 0x87ff_fffc;
const ICR: u32 = BASE + 0x104;
const RBSR: u32 = BASE + 0x10c;
const RBDR: u32 = BASE + 0x110;
const STATUS: u32 = BASE + 0x15c;
const FLAGS: u32 = BASE + 0x160;
const ENABLE: u32 = BASE + 0x164;
const BUSY: u32 = 3;
const RXNE: u32 = 1 << 16;
const COMPLETE: u32 = 1;
const NEVER: u64 = u64::MAX;

#[derive(Clone)]
pub(super) struct Flash {
    graphics: Option<Arc<[u8]>>,
    pub due: u64,
    read: u32,
    filled: u32,
    status2: u8,
}
impl Default for Flash {
    fn default() -> Self {
        // [ASSUMPTION QSPI-02] Provisional second status byte with QE set.
        // It is visible only after a serial status command completes.
        Self {
            graphics: None,
            due: NEVER,
            read: 0,
            filled: 0,
            status2: 2,
        }
    }
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    a >= BASE
        && w == Width::Word
        && a & 3 == 0
        && matches!(a-BASE,0x100..=0x148|0x150|0x158..=0x164)
}
pub(super) fn initialize(r: &mut Registers) {
    r.put(BASE + 0x158, 0x403);
    r.put(FLAGS, 1 << 27);
}
fn active(r: &Registers) -> bool {
    r.word(BASE) & 0x4080 == 128
}
fn source(r: &Registers, profile: ClockConfig, sys: u32) -> u32 {
    let pll = if r.word(PLL1) & 8 == 0 {
        0
    } else {
        profile.pll_hz(r, PLL1).unwrap_or(0)
    };
    match r.word(CGM + 0x398) >> 24 {
        0 => sys,
        1 => sys / 2,
        2 => pll,
        3 => pll / 2,
        _ => 0,
    }
}
impl Flash {
    pub fn attach(&mut self, bytes: Arc<[u8]>) {
        self.graphics = Some(bytes);
    }
    pub fn reset(&mut self) {
        *self = Self {
            graphics: self.graphics.take(),
            status2: self.status2,
            ..Self::default()
        };
    }
    pub fn sync(r: &Registers, irq: &mut Interrupts) {
        let enabled = if active(r) {
            r.word(FLAGS) & r.word(ENABLE)
        } else {
            0
        };
        for (v, mask) in [
            (201, 0x04020200),
            (203, 1 << 27),
            (204, 1),
            (205, 1 << 16),
            (206, 0xe0),
        ] {
            if enabled & mask != 0 {
                irq.raise(v)
            } else {
                irq.clear(v)
            }
        }
    }
    pub fn window(&self, r: &Registers, a: u32, w: Width) -> Option<u32> {
        if !(RX_WINDOW..RX_WINDOW + 4).contains(&a) || a - RX_WINDOW + w as u32 > 4 {
            return None;
        }
        if self.read >= self.filled {
            return Some(0);
        }
        Some(r.read(RBDR + self.read + (a - RX_WINDOW), w))
    }
    pub fn read(&self, r: &Registers, a: u32) -> u32 {
        if a == FLAGS && !active(r) {
            0
        } else {
            r.word(a)
        }
    }
    fn rx_status(&self, r: &mut Registers) {
        let avail = self.filled.saturating_sub(self.read);
        r.put(RBSR, (self.read << 16) | (avail << 8));
        let ready = if avail != 0 { RXNE } else { 0 };
        r.put(STATUS, (r.word(STATUS) & !RXNE) | ready);
        r.put(FLAGS, (r.word(FLAGS) & !RXNE) | ready);
    }
    pub fn configure(&mut self, r: &mut Registers, v: u32) {
        if v & 0x400 != 0 || !active(r) {
            self.read = 0;
            self.filled = 0;
            self.rx_status(r);
        }
        if !active(r) {
            self.due = NEVER;
            r.put(STATUS, 0);
        }
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        a: u32,
        v: u32,
        now: u64,
        profile: ClockConfig,
        sys: u32,
    ) -> bool {
        match a - BASE {
            0x100 => {
                if r.word(STATUS) & BUSY != 0 {
                    r.put(FLAGS, r.word(FLAGS) | 0x40)
                } else {
                    r.put(a, v)
                }
            }
            0x104 => {
                if !active(r) {
                    return true;
                }
                if r.word(STATUS) & BUSY != 0 {
                    r.put(FLAGS, r.word(FLAGS) | 0x40);
                    return true;
                }
                let n = v >> 16;
                // [UNIMPLEMENTED QSPI-03] Selected read commands only.
                // No programming, erase, invented part ID or pretend success.
                if r.word(BASE) & 0x78 != 8 || !(1..=60).contains(&n) {
                    return false;
                }
                let periods = match v & 255 {
                    0x35 | 0x05 => 8 + n * 8,
                    0x03 => 32 + n * 8,
                    0xeb if self.status2 & 2 != 0 => 20 + n * 2,
                    _ => return false,
                };
                let hz = source(r, profile, sys);
                let divider = 1 + u64::from(r.word(BASE + 0x108) & 1 != 0 && v & 255 != 0xeb);
                r.put(a, v);
                r.put(STATUS, r.word(STATUS) | BUSY);
                self.due = if hz == 0 {
                    NEVER
                } else {
                    now.saturating_add(
                        (divider * u64::from(periods) * REFERENCE_HZ).div_ceil(u64::from(hz)),
                    )
                };
            }
            0x108 => {
                if r.word(BASE) & 0x4000 != 0 {
                    r.put(a, v & 0x67)
                }
            }
            0x10c..=0x150 | 0x15c => {} // read-only
            0x158 => r.put(a, v & 0x00fffcff),
            0x160 => {
                if active(r) {
                    r.put(a, r.word(a) & !(v & 0x0c0302e1));
                    if v & RXNE != 0 && self.read < self.filled {
                        self.read += 4;
                        self.rx_status(r);
                    }
                }
            }
            0x164 => r.put(a, v & 0x0c2302e1),
            _ => return false,
        }
        true
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        if now < self.due || self.due == NEVER {
            return;
        }
        self.due = NEVER;
        let cmd = r.word(ICR);
        let count = cmd >> 16;
        let start = r.word(BASE + 0x100);
        self.read = 0;
        self.filled = count;
        for i in 0..count.next_multiple_of(4) {
            let byte = if i >= count {
                0
            } else {
                match cmd & 255 {
                    0x35 => self.status2,
                    0x05 => 0,
                    _ => self
                        .graphics
                        .as_deref()
                        .and_then(|mem| mem.get((start.wrapping_add(i) & 0xffffff) as usize))
                        .copied()
                        .unwrap_or(0xff),
                }
            };
            r.set(RBDR + i, Width::Byte, byte.into());
        }
        r.put(STATUS, r.word(STATUS) & !BUSY);
        r.put(FLAGS, r.word(FLAGS) | COMPLETE);
        self.rx_status(r);
        Self::sync(r, irq);
    }
}
