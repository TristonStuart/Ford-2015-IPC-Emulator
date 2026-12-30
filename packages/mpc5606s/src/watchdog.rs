//! SWT register and counter model. See PXD10RM §4.2.5–4.2.6.
//! [ASSUMPTION SWT-01] Shadow flash is unavailable. Reset WEN is
//! provisionally clear. The nominal 128 kHz counter has no sync jitter.
use e200::{Access, BusFault, FaultKind, Width};
const BASE: u32 = 0xfff38000;
const ENABLE: u32 = 1;
const SOFT_LOCK: u32 = 16;
const HARD_LOCK: u32 = 32;
const INTERRUPT_FIRST: u32 = 64;
const WINDOWED: u32 = 128;
const RESET_ON_INVALID: u32 = 256;
const TICK: u64 = 500;

#[derive(Clone)]
pub(crate) struct Watchdog {
    control: u32,
    period: u32,
    window: u32,
    frozen: u32,
    deadline: u64,
    configuration_first: bool,
    service_first: bool,
    interrupt: bool,
    second: bool,
}
impl Default for Watchdog {
    fn default() -> Self {
        Self {
            control: 0x8000011a,
            period: 1280,
            window: 0,
            frozen: 0,
            deadline: u64::MAX,
            configuration_first: false,
            service_first: false,
            interrupt: false,
            second: false,
        }
    }
}
impl Watchdog {
    pub(crate) fn contains(a: u32) -> bool {
        (BASE..BASE + 24).contains(&a)
    }
    pub(crate) fn deadline(&self) -> u64 {
        self.deadline
    }
    pub(crate) fn irq(&self) -> bool {
        self.interrupt
    }
    pub(crate) fn expired(&mut self, time: u64) -> bool {
        if self.deadline == u64::MAX || time < self.deadline {
            return false;
        }
        if self.second || self.control & INTERRUPT_FIRST == 0 {
            return true;
        }
        self.second = true;
        self.interrupt = true;
        self.reload(self.deadline);
        time >= self.deadline
    }
    fn reload(&mut self, now: u64) {
        self.deadline = now + TICK * u64::from(self.period.max(256))
    }
    fn remaining(&self, now: u64) -> u32 {
        self.deadline.saturating_sub(now).div_ceil(TICK) as u32
    }
    pub(crate) fn read(&self, a: u32, w: Width) -> Result<u32, BusFault> {
        let offset = a - BASE;
        let value = match offset & !3 {
            0 => self.control,
            4 => u32::from(self.interrupt),
            8 => self.period,
            12 => self.window,
            20 if self.control & ENABLE == 0 => self.frozen,
            _ => 0,
        };
        if (a & 3) + w as u32 > 4 {
            return Err(BusFault {
                address: a,
                width: w,
                access: Access::Read,
                kind: FaultKind::Alignment,
            });
        }
        Ok((value >> (8 * (4 - w as u32 - (a & 3)))) & w.mask())
    }
    pub(crate) fn write(&mut self, a: u32, w: Width, v: u32, now: u64) -> Result<bool, BusFault> {
        let fail = |kind| BusFault {
            address: a,
            width: w,
            access: Access::Write,
            kind,
        };
        // [UNIMPLEMENTED SWT-02] Partial writes and debugger freeze are unsupported.
        if w != Width::Word || a & 3 != 0 {
            return Err(fail(FaultKind::UnsupportedRegister));
        }
        let offset = a - BASE;
        let on = self.control & ENABLE != 0;
        let invalid = || {
            if self.control & RESET_ON_INVALID != 0 {
                Ok(true)
            } else {
                Err(fail(FaultKind::ReadOnly))
            }
        };
        if matches!(offset, 0 | 8 | 12) && self.control & (SOFT_LOCK | HARD_LOCK) != 0 {
            return invalid();
        }
        match offset {
            0 => {
                if v & ENABLE == 0 {
                    self.second = false
                }
                if on && v & ENABLE == 0 {
                    self.frozen = self.remaining(now);
                    self.deadline = u64::MAX
                } else if !on && v & ENABLE != 0 {
                    self.reload(now)
                }
                self.control = v & 0xf00001ff;
            }
            4 => {
                if v & 1 != 0 {
                    self.interrupt = false
                }
            }
            8 => self.period = v,
            12 => self.window = v,
            16 => match v as u16 {
                0xc520 => self.configuration_first = true,
                0xd928 if self.configuration_first => {
                    self.configuration_first = false;
                    self.control &= !SOFT_LOCK
                }
                0xa602 | 0xb480 => {
                    if on && self.control & WINDOWED != 0 && self.remaining(now) >= self.window {
                        return invalid();
                    }
                    if v as u16 == 0xb480 && self.service_first && on {
                        self.second = false;
                        self.reload(now)
                    }
                    self.service_first = v as u16 == 0xa602
                }
                _ => {
                    self.service_first = false;
                    self.configuration_first = false
                }
            },
            _ => return invalid(),
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_configuration_requests_reset_and_counter_reloads() {
        let mut w = Watchdog::default();
        assert!(w.write(BASE + 8, Width::Word, 77, 0).unwrap());
        for value in [0xc520, 0xd928] {
            assert!(!w.write(BASE + 16, Width::Word, value, 0).unwrap())
        }
        w.write(BASE + 8, Width::Word, 40, 0).unwrap();
        w.write(BASE, Width::Word, 0x80000109, 0).unwrap();
        assert_eq!(w.deadline(), 256 * TICK);
        for value in [0xa602, 0xb480] {
            w.write(BASE + 16, Width::Word, value, TICK * 10).unwrap();
        }
        assert_eq!(w.deadline(), 266 * TICK);
        w.write(BASE, Width::Word, 0x80000108, TICK * 13).unwrap();
        assert_eq!(w.read(BASE + 20, Width::Word).unwrap(), 253);
        assert_eq!(w.deadline(), u64::MAX);
    }
}
