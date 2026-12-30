//! MPC5606S eMIOS200 peripherals. The two banks share a register layout,
//! but the physical channel masks, clocks and interrupt vectors differ.
mod channel;
mod pins;
use crate::clocks::Clock;
use crate::{REFERENCE_HZ, interrupts::Interrupts, registers::Registers};
use channel::{Channel, FEN, FLAG};
use e200::{FaultKind, Width};
pub(super) const BASE: u32 = 0xc3fa0000;
pub(super) const END: u32 = BASE + 0x8000;
const MDIS: u32 = 1 << 30;
const GTBE: u32 = 1 << 28;
const GPREN: u32 = 1 << 26;
const NEVER: u64 = u64::MAX;

/// Passive signal view. A/B are the active comparators. Pending values can
/// differ until an enabled update at the next period boundary. Edge and
/// period totals are for this channel since peripheral reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelState {
    pub mode: u8,
    pub control: u32,
    pub status: u32,
    pub counter: u16,
    pub a: u16,
    pub b: u16,
    pub pending_a: u16,
    pub pending_b: u16,
    pub source_hz: u32,
    pub divisor: u32,
    pub periods: u64,
    pub invalid_reloads: u64,
    pub edges: u64,
    pub high: bool,
}
#[derive(Clone)]
struct Bank {
    first: usize,
    vector: u16,
    control: u32,
    hold: u32,
    disabled: u32,
    source: Clock,
    delay: u64,
    next: u64,
    deadlines: [u64; 24],
    channels: [Channel; 24],
}
impl Bank {
    fn new(first: usize, vector: u16) -> Self {
        Self {
            first,
            vector,
            control: 0,
            hold: 0,
            disabled: 0,
            source: Clock::OFF,
            delay: 4,
            next: NEVER,
            deadlines: [NEVER; 24],
            channels: Default::default(),
        }
    }
    fn mask(&self) -> u32 {
        0x00ff_ffff & (u32::MAX << self.first)
    }
    fn enabled(&self, n: usize) -> bool {
        self.control & MDIS == 0 && self.disabled & (1 << n) == 0
    }
    fn flags(&self) -> u32 {
        (self.first..24).fold(0, |bits, n| bits | ((self.channels[n].status & FLAG) << n))
    }
    fn irq(&self, irq: &mut Interrupts, n: usize) {
        let even = n & !1;
        let vector = self.vector + ((even - self.first) / 2) as u16;
        let active = self.channels[even..=even + 1]
            .iter()
            .any(|ch| ch.status & FLAG != 0 && ch.control & (FEN | channel::DMA) == FEN);
        if active {
            irq.raise(vector)
        } else {
            irq.clear(vector)
        }
    }
    fn schedule(&mut self, now: u64) {
        let clocked = self.control & (GTBE | GPREN) == (GTBE | GPREN);
        let divisor = self.source.divisor * (1 + ((self.control >> 8) & 255));
        self.next = NEVER;
        for n in self.first..24 {
            let hz = if clocked && self.enabled(n) {
                self.source.hz
            } else {
                0
            };
            let channel = &mut self.channels[n];
            channel.set_clock(Clock { hz, divisor }, now);
            self.deadlines[n] = channel.deadline();
            self.next = self.next.min(self.deadlines[n]);
        }
    }
    // A buffer or clock write must settle all counters at this tick.
    // For a scheduled match, only run the channels with pending events.
    fn advance(&mut self, irq: &mut Interrupts, now: u64, all: bool) {
        self.next = NEVER;
        for n in self.first..24 {
            if !all && self.deadlines[n] > now {
                self.next = self.next.min(self.deadlines[n]);
                continue;
            }
            let ch = &mut self.channels[n];
            let old = ch.status;
            ch.advance(now, self.hold & (1 << n) != 0, self.delay);
            self.deadlines[n] = ch.deadline();
            self.next = self.next.min(self.deadlines[n]);
            if (old ^ ch.status) & FLAG != 0 {
                self.irq(irq, n);
            }
        }
    }
    fn set_source(&mut self, irq: &mut Interrupts, now: u64, source: Clock, delay: u64) {
        if self.source == source && self.delay == delay {
            return;
        }
        self.advance(irq, now, true);
        self.source = source;
        self.delay = delay;
        self.schedule(now);
    }
    fn decode(&self, offset: u32, w: Width) -> Result<Option<(usize, u32)>, FaultKind> {
        if w != Width::Word || offset & 3 != 0 {
            return Err(FaultKind::UnsupportedRegister);
        }
        if offset <= 12 {
            return Ok(None);
        }
        // PXD10RM §9.1 and §9.4.1. A missing channel or reserved address
        // asserts a bus transfer error, even when writing reset values.
        if !(0x20..0x320).contains(&offset) {
            return Err(FaultKind::TransferError);
        }
        let n = (offset / 32 - 1) as usize;
        let reg = offset & 31;
        if n < self.first || reg > 20 {
            return Err(FaultKind::TransferError);
        }
        // [ASSUMPTION EMIOS-02] Treat the optional B and counter registers
        // as absent on IC/OC channels 9–15, which lack local counters.
        if (9..=15).contains(&n) && matches!(reg, 4 | 8) {
            return Err(FaultKind::TransferError);
        }
        Ok(Some((n, reg)))
    }
    fn read(&self, offset: u32, w: Width, now: u64) -> Result<u32, FaultKind> {
        Ok(match self.decode(offset, w)? {
            Some((n, 20)) if self.channels[n].pwm() => return Err(FaultKind::UnsupportedRegister),
            Some((n, reg)) => self.channels[n].read(reg, now),
            None => match offset {
                0 => self.control,
                4 => self.flags(),
                8 => self.hold,
                12 => self.disabled,
                _ => unreachable!(),
            },
        })
    }
    fn write(
        &mut self,
        irq: &mut Interrupts,
        offset: u32,
        w: Width,
        value: u32,
        now: u64,
    ) -> Result<(), FaultKind> {
        let target = self.decode(offset, w)?;
        self.advance(irq, now, true);
        if let Some((n, reg)) = target {
            if !self.channels[n].write(n as u8, reg, value, self.hold & (1 << n) != 0) {
                return Err(FaultKind::UnsupportedRegister);
            }
            self.irq(irq, n);
        } else {
            match offset {
                0 if value & (1 << 27) == 0 => self.control = value & 0x7400_ff00,
                4 => {} // Read-only aggregate, cleared via channel status.
                8 => self.hold = value & self.mask(),
                12 => self.disabled = value & self.mask(),
                _ => return Err(FaultKind::UnsupportedRegister),
            }
        }
        self.schedule(now);
        Ok(())
    }
}
#[derive(Clone)]
pub(super) struct Emios {
    banks: [Bank; 2],
}
impl Default for Emios {
    fn default() -> Self {
        Self {
            banks: [Bank::new(8, 141), Bank::new(16, 157)],
        }
    }
}
impl Emios {
    pub(super) fn invalid_reloads(&self) -> u64 {
        self.banks
            .iter()
            .flat_map(|bank| bank.channels.iter())
            .map(|ch| ch.invalid_reloads)
            .sum()
    }
    pub fn deadline(&self) -> u64 {
        self.banks[0].next.min(self.banks[1].next)
    }
    pub fn advance(&mut self, irq: &mut Interrupts, now: u64) {
        for bank in &mut self.banks {
            if now >= bank.next {
                bank.advance(irq, now, false);
            }
        }
    }
    pub fn clocks(&mut self, irq: &mut Interrupts, now: u64, sources: [Clock; 2], sys_hz: u32) {
        // [MODEL EMIOS-03] Separate auxiliary clocks and prescalers.
        // A clock or gate change resets fractional phase. Round the
        // synchronous output and FLAG delay up to a reference tick.
        let delay = REFERENCE_HZ.div_ceil(u64::from(sys_hz));
        for (bank, source) in self.banks.iter_mut().zip(sources) {
            bank.set_source(irq, now, source, delay);
        }
    }
    pub fn read(&self, a: u32, w: Width, now: u64) -> Result<u32, FaultKind> {
        self.banks[((a - BASE) >> 14) as usize].read(a & 0x3fff, w, now)
    }
    pub fn write(
        &mut self,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) -> Result<(), FaultKind> {
        self.banks[((a - BASE) >> 14) as usize].write(irq, a & 0x3fff, w, v, now)
    }
    pub(super) fn absent_register(&self, a: u32, w: Width) -> bool {
        if !(BASE..END).contains(&a) || w != Width::Word || a & 3 != 0 {
            return false;
        }
        let offset = a & 0x3fff;
        if !(0x20..0x420).contains(&offset) || offset & 31 > 20 {
            return false;
        }
        let bank = &self.banks[((a - BASE) >> 14) as usize];
        bank.decode(offset, w) == Err(FaultKind::TransferError)
    }
    pub fn state(&self, module: u8, channel: u8, now: u64) -> Option<ChannelState> {
        let bank = self.banks.get(module as usize)?;
        let n = channel as usize;
        if n < bank.first {
            return None;
        }
        Some(bank.channels.get(n)?.state(now))
    }
    /// SGL PWM inputs 0–7 come from eMIOS0 channels 16–23, then
    /// inputs 8–15 from the same channel numbers in eMIOS1.
    pub fn pwm(&self, input: usize) -> bool {
        self.banks[input / 8].channels[16 + input % 8].high()
    }
    // [ASSUMPTION EMIOS-07] Assign the F0 through F15 and F0
    // through F7 DMA inputs in physical channel order. Table 13-4
    // numbers the flags separately from the UC register indices.
    fn route(source: u8) -> (usize, usize) {
        match source {
            15..=30 => (0, 8 + usize::from(source - 15)),
            31..=38 => (1, 16 + usize::from(source - 31)),
            _ => unreachable!(),
        }
    }
    pub fn request(&self, source: u8, clocked: [bool; 2]) -> bool {
        let (unit, n) = Self::route(source);
        let bank = &self.banks[unit];
        let ch = &bank.channels[n];
        let enable = channel::DMA | FEN;
        clocked[unit] && bank.enabled(n) && ch.control & enable == enable && ch.status & FLAG != 0
    }
    pub fn acknowledge(&mut self, irq: &mut Interrupts, source: u8) {
        let (unit, n) = Self::route(source);
        let bank = &mut self.banks[unit];
        if bank.channels[n].control & channel::DMA != 0 {
            // Use the same FLAG and overrun clear as a software write.
            bank.channels[n].write(n as u8, 16, FLAG, false);
            bank.irq(irq, n)
        }
    }
    pub fn output(&self, r: &Registers, pad: u8) -> Option<(u8, u8, bool)> {
        let (module, n) = pins::output_route(r, pad)?;
        let ch = &self.banks[module].channels[n];
        (ch.mode() != 0).then_some((module as u8, n as u8, ch.high()))
    }
    pub fn refresh_inputs(&mut self, r: &Registers, irq: &mut Interrupts) {
        // [MODEL EMIOS-04] SIUL selects the sampled pad. Digital input
        // edges have no propagation delay or analog pad model.
        for (module, bank) in self.banks.iter_mut().enumerate() {
            for n in bank.first..24 {
                let level = pins::input(r, module, n);
                let enabled = bank.enabled(n);
                let ch = &mut bank.channels[n];
                let old = ch.status;
                ch.input(level, enabled);
                if (old ^ ch.status) & FLAG != 0 {
                    bank.irq(irq, n);
                }
            }
        }
    }
}
