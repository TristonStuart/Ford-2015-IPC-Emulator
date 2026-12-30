//! Provisional MPC5606S-family peripherals. Register access is big endian.
//! The CPU and vehicle are separate and never inspected by a peripheral.
mod dcu;
mod dma;
mod flexcan;
mod interrupts;
mod registers;
mod stepper;
mod timers;
mod watchdog;
use can::Frame;
pub use dma::Transfer;
use e200::{Access, BusFault, FaultKind, Width};
use registers::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    #[default]
    Strict,
    Compatibility,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Hits {
    pub reads: u64,
    pub writes: u64,
}
/// Host observation, separate from the provisional reset-cause register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetCause {
    Software,
    WatchdogExpired,
    WatchdogAccess,
    Host,
}

pub struct Tick {
    pub frame_due: bool,
    pub transmitted: Vec<Frame>,
}

pub struct Peripherals {
    r: Registers,
    watchdog: watchdog::Watchdog,
    irq: interrupts::Interrupts,
    timers: timers::Timers,
    display: dcu::ScanClock,
    stepper: stepper::Stepper,
    can: flexcan::FlexCan,
    mode: Coverage,
    pub unmodeled: BTreeMap<u32, Hits>,
    pub reset_requested: Option<ResetCause>,
    pub dma_count: u64,
}
impl Peripherals {
    pub fn new(mode: Coverage) -> Self {
        Self {
            r: Registers::cold(),
            watchdog: Default::default(),
            irq: Default::default(),
            timers: Default::default(),
            display: Default::default(),
            stepper: Default::default(),
            can: Default::default(),
            mode,
            unmodeled: Default::default(),
            reset_requested: None,
            dma_count: 0,
        }
    }
    pub fn functional_reset(&mut self) {
        let counts = std::mem::take(&mut self.unmodeled);
        let dma = self.dma_count;
        *self = Self::new(self.mode);
        self.unmodeled = counts;
        self.dma_count = dma;
        // [ASSUMPTION RESET-01] Provisional functional-reset cause latch.
        self.r.set(CGM + 0x4002, Width::Half, 0);
        self.r.set(CGM + 0x4000, Width::Half, 4);
    }
    pub const fn mapped(a: u32) -> bool {
        matches!(a,0xc3f80000..=0xc3ffffff|0xffe00000..=0xffffffff)
    }
    fn check(a: u32, w: Width, access: Access) -> Result<(), BusFault> {
        if !Self::mapped(a) || !a.checked_add(w as u32 - 1).is_some_and(Self::mapped) {
            return Err(BusFault {
                address: a,
                width: w,
                access,
                kind: FaultKind::Unmapped,
            });
        }
        Ok(())
    }
    /// Passive storage view, including registers with read side effects.
    pub fn peek(&self, a: u32, w: Width) -> Option<u32> {
        Self::check(a, w, Access::Read).ok()?;
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w).ok();
        }
        Some(self.r.read(a, w))
    }
    fn coverage(&mut self, a: u32, w: Width, access: Access) -> Result<(), BusFault> {
        Self::check(a, w, access)?;
        // [MODEL REG-01] These modeled blocks have partial register semantics.
        // Access elsewhere either stops or is counted as a compatibility fallback.
        let known = matches!(a,
          0xc3f90400..=0xc3f909ff | 0xc3fdc000..=0xc3fdc00f |
          0xc3fe00a0 | 0xc3fe00c0 | 0xc3fe4000..=0xc3fe4003 |
          0xc3ff0000 | 0xc3ff0100..=0xc3ff013f |
          0xffe00100..=0xffe001ff | 0xffe60020..=0xffe6002f |
          0xffe61000..=0xffe63fff | 0xffe7c000..=0xffe7ffff |
          0xfff3c000..=0xfff3c007 | 0xfff4401c..=0xfff4401f |
          0xfff44024 | 0xfff45000..=0xfff453ff | 0xfff48008 |
          0xfff48018 | 0xfff48040..=0xfff481ff |
          0xfffa8104 | 0xfffa815c | 0xfffa8160 |
          0xfffc0000 | 0xfffc0020 | 0xfffc4000..=0xfffc4013 |
          0xfffc4020..=0xfffc4033 | 0xfffc4080..=0xfffc447f | 0xfffc4880..=0xfffc497f);
        if !known {
            let hits = self.unmodeled.entry(a).or_default();
            if access == Access::Read {
                hits.reads += 1
            } else {
                hits.writes += 1
            }
            if self.mode == Coverage::Strict {
                return Err(BusFault {
                    address: a,
                    width: w,
                    access,
                    kind: FaultKind::UnsupportedRegister,
                });
            }
        }
        Ok(())
    }
    pub fn drive_pin(&mut self, pin: u8, high: bool) {
        self.r
            .set(0xc3f90800 + u32::from(pin), Width::Byte, high.into())
    }
    pub fn output_pin(&self, pin: u8) -> bool {
        self.r.read(0xc3f90600 + u32::from(pin), Width::Byte) & 1 != 0
    }
    pub fn read(&mut self, a: u32, w: Width, now: u64) -> Result<u32, BusFault> {
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w);
        }
        self.coverage(a, w, Access::Read)?;
        let raw = self.r.read(a, w);
        if a == 0xfffc400a {
            self.can.unlock(&mut self.r)
        }
        if w == Width::Half && (0xffe61000..0xffe64000).contains(&a) && a & 2047 <= 4 {
            return Ok(self.stepper.status(&mut self.r, a, now));
        }
        Ok(self.timers.read(&self.r, a, now, raw))
    }
    pub fn write(
        &mut self,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) -> Result<Option<Transfer>, BusFault> {
        if watchdog::Watchdog::contains(a) {
            if self.watchdog.write(a, w, v, now)? {
                self.reset_requested = Some(ResetCause::WatchdogAccess)
            }
            return Ok(None);
        }
        self.coverage(a, w, Access::Write)?;
        let r = &mut self.r;
        let old = r.read(a, w);
        r.set(a, w, v);
        if (0xffe61000..0xffe64000).contains(&a) && w == Width::Half {
            self.stepper.write(r, a, v, old, now)
        }
        if a == ME + 4 && w == Width::Word && v & 0xffff == 0xa50f {
            if v >> 28 == 0 {
                self.reset_requested = Some(ResetCause::Software)
            } else {
                // [ASSUMPTION CLOCK-01] Mode and lock transitions complete
                // without a calibrated oscillator delay.
                r.put(ME, (v & 0xf0000000) | (r.word(ME + 0x30) & 15) | 0x30);
                r.put(ME + 12, r.word(ME + 12) | 1);
            }
        }
        if [ME + 12, CGM + 0x4000, CGM + 0x4002, 0xc3f90014, DCU + 0x1ec].contains(&a) {
            r.set(a, w, old & !v)
        }
        // [MODEL QSPI-01] The initial identification operation completes
        // immediately. No timed serial flash command sequencer yet.
        if a == 0xfffa8104 && w == Width::Word && v == 0x10035 {
            r.put(0xfffa815c, r.word(0xfffa815c) | 0x10000)
        }
        if a == 0xfffa8160 && w == Width::Word && v & 0x10000 != 0 {
            r.put(0xfffa815c, r.word(0xfffa815c) & !0x10000)
        }
        if a == CGM + 0xa0 || a == CGM + 0xc0 {
            r.put(a, v | 8)
        }
        if a == 0xfffc0000 || a == 0xfffc4000 {
            let mut ctl = r.word(a) & !0x02000000;
            if ctl & 0x80000000 != 0 {
                ctl |= 0x100000
            } else {
                ctl &= !0x100000
            }
            if ctl & 0x10000000 != 0 {
                ctl |= 0x09000000
            } else {
                ctl &= !0x09000000
            }
            r.put(a, ctl);
        }
        if w == Width::Word && matches!(a, 0xfffc4020 | 0xfffc0020) {
            r.set(a, w, old & !(v & 7))
        }
        if matches!(a & 0x3fff, 0x30 | 0x2c) && (0xfffc0000..0xfffc8000).contains(&a) {
            r.set(a, w, old & !v)
        }
        if (0xfffc4080..0xfffc4480).contains(&a) && a & 15 == 0 {
            self.can.start(r, a, now)
        }
        self.timers.write(r, &mut self.irq, a, v, old, now);
        if (TCD..TCD + 0x400).contains(&a) && (a + w as u32 - TCD) % 32 == 0 && v & 1 != 0 {
            return Transfer::start(r, ((a - TCD) >> 5) as u8).map(Some);
        }
        if a == DMA + 30 && w == Width::Byte {
            return Transfer::start(r, (v & 31) as u8).map(Some);
        }
        if a == DMA + 28 && w == Width::Byte {
            r.put(DMA + 0x24, r.word(DMA + 0x24) & !(1 << (v & 31)));
            self.irq.clear(11 + (v & 31) as u16);
        }
        if a == DMA + 31 && w == Width::Byte {
            let p = TCD + 32 * (v & 31) + 30;
            r.set(p, Width::Half, r.half(p) & !128)
        }
        if a == INTC + 24 {
            self.irq.end(r)
        }
        if a == DCU + 0x1d0 {
            self.display.mode(v, now)
        }
        Ok(None)
    }
    pub fn finish_dma(&mut self, transfer: &Transfer) {
        let ch = transfer.channel;
        let a = TCD + 32 * u32::from(ch);
        let r = &mut self.r;
        let csr = r.half(a + 30);
        r.put(a, transfer.source.wrapping_add(r.word(a + 12)));
        r.put(a + 16, transfer.destination.wrapping_add(r.word(a + 24)));
        r.set(a + 20, Width::Half, r.half(a + 28));
        r.set(a + 30, Width::Half, (csr & !65) | 128);
        if csr & 2 != 0 {
            r.put(DMA + 0x24, r.word(DMA + 0x24) | (1 << ch));
            self.irq.raise(11 + u16::from(ch))
        }
        self.dma_count += 1;
    }
    pub fn receive(&mut self, f: Frame, now: u64) -> bool {
        self.can.accept(&mut self.r, &mut self.irq, f, now)
    }
    pub fn deadline(&self) -> u64 {
        self.timers
            .next()
            .min(self.watchdog.deadline())
            .min(self.can.deadline())
            .min(self.display.deadline())
    }
    pub fn interrupt(&mut self) -> Option<u16> {
        self.irq.next(&mut self.r)
    }
    pub fn advance(&mut self, time: u64) -> Tick {
        if time >= self.watchdog.deadline() {
            self.reset_requested = Some(ResetCause::WatchdogExpired)
        }
        let transmitted = self.can.advance(&mut self.r, &mut self.irq, time);
        self.timers.advance(&mut self.r, &mut self.irq, time);
        let frame_due = self.display.advance(&mut self.r, &mut self.irq, time);
        Tick {
            frame_due,
            transmitted,
        }
    }
}
