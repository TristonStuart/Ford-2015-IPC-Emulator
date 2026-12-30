//! Real-time counter and autonomous periodic interrupt. PXD10RM chapter 31.
//! The time origin is a virtual tick, never the host date or wall clock.
use crate::{ClockConfig, REFERENCE_HZ, interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xc3fec000;
const CONTROL: u32 = BASE + 4;
const STATUS: u32 = BASE + 8;
const COUNT: u32 = BASE + 12;
const ENABLE: u32 = 1 << 31;
const RTC_IE: u32 = 1 << 30;
const WRAP_IE: u32 = 1 << 28;
const API_EN: u32 = 1 << 15;
const API_IE: u32 = 1 << 14;
const RTC_FLAG: u32 = 1 << 29;
const API_FLAG: u32 = 1 << 13;
const WRAP: u32 = 1 << 10;
const NEVER: u64 = u64::MAX;
pub(super) fn handles(a: u32, w: Width) -> bool {
    (BASE..BASE + 16).contains(&a) && a & 3 == 0 && w == Width::Word
}
#[derive(Clone)]
pub(super) struct Counter {
    start: u64,
    hz: u32,
    divisor: u64,
    api: u64,
    rtc: u64,
    roll: u64,
}
impl Default for Counter {
    fn default() -> Self {
        Self {
            start: 0,
            hz: 0,
            divisor: 1,
            api: NEVER,
            rtc: NEVER,
            roll: NEVER,
        }
    }
}
pub(super) fn sync(r: &mut Registers, irq: &mut Interrupts) {
    let ctrl = r.word(CONTROL);
    let status = r.word(STATUS);
    // [ASSUMPTION RTC-01] The wake signal is independent of the
    // interrupt mask. Represent it at the compare tick without skew.
    crate::wakeup::internal(
        r,
        ctrl & API_EN != 0 && status & API_FLAG != 0,
        status & RTC_FLAG != 0 || (ctrl & WRAP_IE != 0 && status & WRAP != 0),
    );
    if ctrl & RTC_IE != 0 && (status & RTC_FLAG != 0 || (ctrl & WRAP_IE != 0 && status & WRAP != 0))
    {
        irq.raise(38)
    } else {
        irq.clear(38)
    }
    if ctrl & API_IE != 0 && status & API_FLAG != 0 {
        irq.raise(39)
    } else {
        irq.clear(39)
    }
}
/// Slow oscillators belong to the always-on domain. A fast
/// oscillator must also be powered by the standby configuration.
pub(super) fn clock_available(r: &Registers, config: u32) -> bool {
    match (r.word(CONTROL) >> 12) & 3 {
        2 => config & 0x10 != 0,
        3 => config & 0x20 != 0,
        _ => true,
    }
}
fn next_after(now: u64, previous: u64, interval: u64) -> u64 {
    now.saturating_add(interval - (now - previous) % interval)
}
impl Counter {
    fn count(&self, now: u64) -> u64 {
        (u128::from(now.saturating_sub(self.start)) * u128::from(self.hz)
            / u128::from(REFERENCE_HZ * self.divisor)) as u64
    }
    pub fn read(&self, r: &Registers, a: u32, now: u64) -> u32 {
        if a == COUNT {
            self.count(now) as u32
        } else {
            r.word(a)
        }
    }
    pub fn deadline(&self) -> u64 {
        let due = self.api.min(self.rtc).min(self.roll);
        if self.hz == 0 || due == NEVER {
            return NEVER;
        }
        let ticks = (u128::from(due) * u128::from(REFERENCE_HZ * self.divisor))
            .div_ceil(u128::from(self.hz));
        self.start
            .saturating_add(u64::try_from(ticks).unwrap_or(NEVER))
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
        config: ClockConfig,
    ) -> bool {
        match a {
            BASE => r.put(a, v & ENABLE),
            STATUS => r.put(a, r.word(a) & !v),
            COUNT => {} // read-only
            CONTROL => {
                let old = r.word(a);
                let mut next = v;
                if next & ENABLE != 0 && old & ENABLE != 0 {
                    // Source and compare latch while the counter is disabled.
                    let hold = 0x0fff3c00
                        | if old & API_EN != 0 && next & API_EN != 0 {
                            1023
                        } else {
                            0
                        };
                    next = (next & !hold) | (old & hold);
                }
                if next & API_EN != 0 && matches!(next & 1023, 1..=3) {
                    return false;
                }
                r.put(a, next);
                if next & ENABLE == 0 {
                    *self = Self::default();
                    r.put(STATUS, 0);
                } else {
                    if old & ENABLE == 0 {
                        // [ASSUMPTION RTC-01] Nominal low-speed sources,
                        // no inter-domain read skew.
                        self.hz = match (next >> 12) & 3 {
                            0 => 32768,
                            1 => 128000,
                            2 => 16_000_000,
                            _ => config.crystal_hz.map_or(0, |hz| hz.get()),
                        };
                        self.divisor = (if next & 0x800 != 0 { 512 } else { 1 })
                            * (if next & 0x400 != 0 { 32 } else { 1 });
                        self.start = now;
                        self.roll = 1 << 32;
                        let cmp = (next >> 16) & 4095;
                        self.rtc = if cmp == 0 {
                            NEVER
                        } else {
                            u64::from(cmp) << 10
                        };
                    }
                    if next & API_EN == 0 || next & 1023 == 0 {
                        self.api = NEVER;
                    } else if old & (API_EN | ENABLE) != (API_EN | ENABLE) {
                        self.api = self.count(now) + u64::from(next & 1023) + 3;
                    }
                }
            }
            _ => return false,
        }
        sync(r, irq);
        true
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        if self.hz == 0 || now < self.deadline() {
            return;
        }
        let count = self.count(now);
        let mut status = r.word(STATUS);
        if count >= self.api {
            status |= API_FLAG;
            self.api = next_after(count, self.api, u64::from(r.word(CONTROL) & 1023) + 1);
        }
        if count >= self.rtc {
            status |= RTC_FLAG;
            self.rtc = next_after(count, self.rtc, 1 << 22);
        }
        if count >= self.roll {
            status |= WRAP;
            self.roll = next_after(count, self.roll, 1 << 32);
        }
        r.put(STATUS, status);
        sync(r, irq);
    }
}
