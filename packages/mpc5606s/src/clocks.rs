//! Clock generation (PXD10RM ch. 8). Time outside the MCU is measured
//! in reference ticks, even when firmware changes the system frequency.
use crate::registers::{CGM, ME, Registers};
use std::num::NonZeroU32;

pub const REFERENCE_HZ: u64 = 64_000_000;
pub(crate) const FIRC_HZ: u32 = 16_000_000;
pub(crate) const FXOSC: u32 = CGM;
pub(crate) const PLL0: u32 = CGM + 0xa0;
pub(crate) const PLL1: u32 = CGM + 0xc0;
pub(crate) const SELECT_STATUS: u32 = CGM + 0x378;
const LOCK: u32 = 8;
const LOCK_EVENT: u32 = 16;
const FX_READY: u32 = 128;

/// [ASSUMPTION CLOCK-02] No crystal measurement yet. 4 MHz is consistent
/// with 64 MHz at the programmed 64/4 PLL ratio. None means absent.
/// The acquisition interval is an adjustable estimate, not measured time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockConfig {
    pub crystal_hz: Option<NonZeroU32>,
    pub lock_us: u32,
}
impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            crystal_hz: NonZeroU32::new(4_000_000),
            lock_us: 200,
        }
    }
}

/// Keep the auxiliary divider as a ratio. Rounding the effective Hz
/// first shifts a counter match even on the very first divided clock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Clock {
    pub hz: u32,
    pub divisor: u32,
}
impl Clock {
    pub const OFF: Self = Self { hz: 0, divisor: 1 };
}

impl ClockConfig {
    pub(crate) fn startup_ticks(self, r: &Registers) -> u64 {
        let Some(hz) = self.crystal_hz else {
            return u64::MAX;
        };
        let ctl = r.word(FXOSC);
        if ctl >> 31 != 0 {
            return 0;
        }
        let periods = (ctl >> 16 & 255) * 512;
        (u64::from(periods) * REFERENCE_HZ).div_ceil(u64::from(hz.get()))
    }
    pub(crate) fn pll_hz(self, r: &Registers, address: u32) -> Option<u32> {
        let hz = u64::from(self.crystal_hz?.get());
        let cr = r.word(address);
        if address == PLL0 && cr & 0x80 != 0 {
            return u32::try_from(hz / 2).ok().filter(|v| *v > 0);
        }
        let input = (cr >> 26 & 15) + 1;
        let output = 2u32 << (cr >> 24 & 3);
        let multiplier = cr >> 16 & 127;
        if input == 16 || !(32..=96).contains(&multiplier) {
            return None;
        }
        let rate = hz * u64::from(multiplier) / u64::from(input * output);
        u32::try_from(rate).ok().filter(|v| *v > 0)
    }
    /// Auxiliary selectors 0..2 use the same source codes. Preserve
    /// the input divisor as a ratio, including after a change of source.
    pub(super) fn auxiliary(self, r: &Registers, select: u32) -> Clock {
        let enabled = r.word(ME);
        let (hz, divisor) = match r.word(select) >> 24 {
            0 if enabled & 0x20 != 0 => (
                self.crystal_hz.map(NonZeroU32::get),
                1 + ((r.word(FXOSC) >> 8) & 31),
            ),
            1 if enabled & 0x10 != 0 => (Some(FIRC_HZ), 1 + ((r.word(CGM + 0x60) >> 8) & 31)),
            2 if r.word(PLL1) & LOCK != 0 => (self.pll_hz(r, PLL1), 1),
            3 if r.word(PLL0) & LOCK != 0 => (self.pll_hz(r, PLL0), 1),
            _ => return Clock::OFF,
        };
        Clock {
            hz: hz.unwrap_or(0),
            divisor,
        }
    }
    /// CGM_AC1/2_SC and DC0, PXD10RM tables 8-9 through 8-12.
    pub(super) fn emios_clocks(self, r: &Registers) -> [Clock; 2] {
        [CGM + 0x388, CGM + 0x390].map(|select| {
            let dc = r.word(select + 4) >> 24;
            if dc & 128 == 0 {
                return Clock::OFF;
            }
            let mut source = self.auxiliary(r, select);
            source.divisor *= (dc & 15) + 1;
            source
        })
    }
    pub(crate) fn source_hz(self, r: &Registers, source: u32) -> Option<u32> {
        match source {
            0 => Some(FIRC_HZ),
            1 => Some(FIRC_HZ / ((r.word(CGM + 0x60) >> 8 & 31) + 1)),
            3 => Some(self.crystal_hz?.get() / ((r.word(FXOSC) >> 8 & 31) + 1)).filter(|v| *v > 0),
            4 => self.pll_hz(r, PLL0),
            _ => None,
        }
    }
}

/// Affine mapping for clocks driven by SYSCLK. An active timer keeps
/// its remaining source cycles when the system clock changes.
#[derive(Clone)]
pub(crate) struct Domain {
    base_time: u64,
    base_cycles: u64,
    hz: u32,
    remainder: u64,
}
impl Domain {
    pub fn new(now: u64) -> Self {
        Self {
            base_time: now,
            base_cycles: 0,
            hz: FIRC_HZ,
            remainder: 0,
        }
    }
    pub fn hz(&self) -> u32 {
        self.hz
    }
    pub fn select(&mut self, hz: u32, now: u64) {
        if hz == self.hz {
            return;
        }
        self.base_cycles = self.at(now);
        self.base_time = now;
        self.hz = hz;
        self.remainder = 0;
    }
    pub fn at(&self, time: u64) -> u64 {
        let ticks = time.saturating_sub(self.base_time);
        let elapsed = if u64::from(self.hz) == REFERENCE_HZ {
            ticks
        } else {
            (u128::from(ticks) * u128::from(self.hz) / u128::from(REFERENCE_HZ)) as u64
        };
        self.base_cycles.saturating_add(elapsed)
    }
    pub fn time_of(&self, cycles: u64) -> u64 {
        if cycles == u64::MAX || self.hz == 0 {
            return u64::MAX;
        }
        let distance = cycles.saturating_sub(self.base_cycles);
        if u64::from(self.hz) == REFERENCE_HZ {
            return self.base_time.saturating_add(distance);
        }
        let ticks = (u128::from(distance) * u128::from(REFERENCE_HZ)).div_ceil(u128::from(self.hz));
        self.base_time
            .saturating_add(u64::try_from(ticks).unwrap_or(u64::MAX))
    }
    #[inline(always)]
    pub fn elapsed_ticks(&mut self, cpu_cycles: u32) -> u64 {
        if u64::from(self.hz) == REFERENCE_HZ {
            return cpu_cycles.into();
        }
        if self.hz == 0 {
            return 0;
        }
        let scaled = u64::from(cpu_cycles) * REFERENCE_HZ + self.remainder;
        self.remainder = scaled % u64::from(self.hz);
        scaled / u64::from(self.hz)
    }
}

pub(crate) fn initialize(r: &mut Registers) {
    r.put(FXOSC, 0x00800000);
    r.put(CGM + 0x80, 0x300);
    for pll in [PLL0, PLL1] {
        r.put(pll, 0x01400000)
    }
    r.put(CGM + 0x100, 6);
    r.put(CGM + 0x108, 4095);
    r.put(CGM + 0x37c, 0x80808000);
    for a in [0x38c, 0x394] {
        r.put(CGM + a, 0x80000000)
    }
}
pub(crate) fn ready(r: &mut Registers) {
    if r.word(FXOSC) & 0x80000000 == 0 {
        r.put(FXOSC, r.word(FXOSC) | FX_READY)
    }
}
pub(crate) fn lock(r: &mut Registers, addr: u32, on: bool) {
    let cr = r.word(addr);
    if (cr & LOCK != 0) != on {
        r.put(addr, (cr ^ LOCK) | LOCK_EVENT)
    }
}
/// Mask writes in their big-endian byte lanes. Preserve read-only flags,
/// and never clear sticky state on an unrelated byte write.
pub(crate) fn write(r: &mut Registers, a: u32, lanes: u32, data: u32) -> bool {
    let old = r.word(a);
    let next = (old & !lanes) | data;
    let masked = match a - CGM {
        0x000 => (old & 0x80000000) | (next & 0x80ff9f00) | (old & FX_READY & !data),
        0x060 => next & 0x003f1f00,
        0x080 => next & 0x001f1f00 | 0x10,
        0x0a0 | 0x0c0 => {
            let writable = if a == PLL0 { 0x3f7f0184 } else { 0x3f7f0104 };
            (old & (LOCK | 0x40)) | (old & (LOCK_EVENT | 2) & !data) | (next & writable)
        }
        // [MODEL CLOCK-03] Modulation configuration is readable.
        // Nominal frequencies are used, without spread-spectrum jitter.
        0x0a4 | 0x0c4 => next & 0xbfffffff,
        0x100 if next & 0x00800001 == 0 => next & 0x0306,
        0x104 if data == 0 => old,
        0x108 | 0x10c => next & 0x0fff,
        0x110 => old & !(data & 7),
        0x118 => next & 0x000fffff,
        0x370 => next & 1,
        0x374 => next & 0x37000000,
        0x37c | 0x38c | 0x394 => {
            let mut v = 0;
            let slots = if a == CGM + 0x37c { 3 } else { 1 };
            for idx in 0..slots {
                let shift = 24 - idx * 8;
                let lane = (next >> shift) & 255;
                let saved = old >> shift & 15;
                v |= if lane & 128 != 0 { lane & 0x8f } else { saved } << shift;
            }
            v
        }
        0x380 | 0x388 | 0x390 | 0x398 => next & 0x0f000000,
        _ => return false,
    };
    r.put(a, masked);
    true
}
pub(crate) fn readable(a: u32) -> bool {
    matches!(
        a - CGM,
        0x000
            | 0x060
            | 0x080
            | 0x0a0
            | 0x0a4
            | 0x0c0
            | 0x0c4
            | 0x100
            | 0x104
            | 0x108
            | 0x10c
            | 0x110
            | 0x118
            | 0x370
            | 0x374
            | 0x378
            | 0x37c
            | 0x380
            | 0x388
            | 0x38c
            | 0x390
            | 0x394
            | 0x398
    )
}
