//! ADC0 normal internal conversions. PXD10RM §5.3.1–5.3.6 and Table 5-5.
//! The board supplies analog input levels. Only the converter writes data
//! registers. Time in this module is counted in system clock periods.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;

pub(super) const BASE: u32 = 0xffe00000;
const MSR: u32 = BASE + 4;
const ISR: u32 = BASE + 0x10;
const PENDING: u32 = BASE + 0x18;
const IMR: u32 = BASE + 0x20;
const CIMR: u32 = BASE + 0x28;
const WTISR: u32 = BASE + 0x30;
const WTIMR: u32 = BASE + 0x34;
const TRC: u32 = BASE + 0x50;
const THRHLR: u32 = BASE + 0x60;
const THREN: u32 = 1 << 15;
const THRINV: u32 = 1 << 14;
const DMAE: u32 = BASE + 0x40;
const DMAR1: u32 = BASE + 0x48;
const TIMING: u32 = BASE + 0x98;
const CHANNELS: u32 = BASE + 0xa8;
const DATA: u32 = BASE + 0x180;
const INTERNAL: u32 = 0x1fbff; // 32–41, 43–48 in the provisional device table.
const OVERWRITE: u32 = 1 << 31;
const LEFT: u32 = 1 << 30;
const SCAN: u32 = 1 << 29;
const START: u32 = 1 << 24;
const DIRECT: u32 = 1 << 8;
const POWER_DOWN: u32 = 1;
const VALID: u32 = 1 << 19;
const OVERW: u32 = 1 << 18;
const EOC: u32 = 2;
const ECH: u32 = 1;

pub(super) fn initialize(r: &mut Registers) {
    r.put(BASE, POWER_DOWN);
    r.put(MSR, POWER_DOWN);
    for off in [0x60, 0x64, 0x68, 0x6c] {
        r.put(BASE + off, 0x03ff0000)
    }
    for off in [0x98, 0x9c] {
        r.put(BASE + off, 0x203)
    }
}
fn supported(index: u32) -> bool {
    index < 17 && INTERNAL & (1 << index) != 0
}
fn data(a: u32) -> bool {
    (DATA..=DATA + 64).contains(&a) && supported((a - DATA) / 4)
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word
        && a & 3 == 0
        && (matches!(
            a - BASE,
            0 | 4 | 0x10 | 0x18..=0x20 | 0x28..=0x34 | 0x40 | 0x48..=0x6c
                | 0x98 | 0x9c | 0xa8 | 0xac | 0xb8 | 0xbc | 0xc4 | 0xc8
        ) || data(a))
}
#[derive(Clone)]
enum Phase {
    Idle,
    Sampling { evaluation: u64 },
    Evaluating { sample: u32 },
}
#[derive(Clone)]
pub(super) struct Adc {
    pub inputs: [u16; 17],
    remaining: u32,
    dma: u32,
    phase: Phase,
    pub due: u64,
}
impl Default for Adc {
    fn default() -> Self {
        Self {
            inputs: [0; 17],
            remaining: 0,
            dma: 0,
            phase: Phase::Idle,
            due: u64::MAX,
        }
    }
}
fn sync(r: &Registers, irq: &mut Interrupts) {
    // [MODEL ADC-01] One ADC_EOC line. Use the channel mask for
    // individual conversions and the global enable for chain completion.
    let flags = r.word(ISR) & r.word(IMR);
    if flags & ECH != 0 || (flags & EOC != 0 && r.word(PENDING) & r.word(CIMR) != 0) {
        irq.raise(62)
    } else {
        irq.clear(62)
    }
    if r.word(WTISR) & r.word(WTIMR) != 0 {
        irq.raise(64)
    } else {
        irq.clear(64)
    }
}

// [MODEL ADC-05] PXD10RM §5.3.4, tables 5-4 and 5-13. Compare the
// converter result even if the unread data register rejects the new
// value. THRINV affects a physical output only, not the interrupt flags.
// An in-range conversion cannot acknowledge an earlier violation.
fn compare_thresholds(r: &mut Registers, channel: u32, sample: u32) {
    let mut flags = 0;
    for n in 0..4 {
        let control = r.word(TRC + 4 * n);
        if control & (THREN | 0x7f) != (THREN | channel) {
            continue;
        }
        let limits = r.word(THRHLR + 4 * n);
        // The documented low test takes precedence if the bounds cross.
        if sample < (limits & 0x3ff) {
            flags |= 1 << n;
        } else if sample > limits >> 16 {
            flags |= 1 << (4 + n);
        }
    }
    if flags != 0 {
        r.put(WTISR, r.word(WTISR) | flags)
    }
}
impl Adc {
    pub fn request(&self) -> bool {
        self.dma != 0
    }
    pub fn acknowledge(&mut self, r: &Registers) {
        // [MODEL ADC-04] One shared request. In acknowledge mode
        // one accepted transfer releases the coalesced pending level.
        if r.word(DMAE) & 2 == 0 {
            self.dma = 0
        }
    }
    pub fn read(&mut self, r: &mut Registers, a: u32) -> u32 {
        let value = r.word(a);
        if data(a) {
            r.put(a, value & !VALID);
            if r.word(DMAE) & 2 != 0 {
                self.dma &= !(1 << ((a - DATA) / 4))
            }
        }
        value
    }
    pub fn drive(&mut self, channel: u8, value: u16) -> bool {
        let Some(index) = channel.checked_sub(32) else {
            return false;
        };
        if value > 1023 || !supported(index.into()) {
            return false;
        }
        self.inputs[index as usize] = value;
        true
    }
    fn idle(&mut self, r: &mut Registers) {
        self.remaining = 0;
        self.phase = Phase::Idle;
        self.due = u64::MAX;
        r.put(MSR, r.word(BASE) & 0x21);
    }
    fn start(&mut self, r: &mut Registers, now: u64) {
        let mcr = r.word(BASE);
        if mcr & SCAN == 0 {
            r.put(BASE, mcr & !START);
        }
        self.remaining = r.word(CHANNELS) & INTERNAL;
        if self.remaining == 0 {
            r.put(ISR, r.word(ISR) | ECH);
            r.put(BASE, r.word(BASE) & !START);
            self.idle(r);
        } else {
            self.sample(r, now);
        }
    }
    fn sample(&mut self, r: &mut Registers, now: u64) {
        // [ASSUMPTION ADC-02] Ascending channel order, ideal 10-bit
        // sampling at the end of the aperture. Peripheral clock = SYSCLK.
        let channel = 32 + self.remaining.trailing_zeros();
        let timing = r.word(TIMING);
        let divider = if r.word(BASE) & DIRECT == 0 { 2u64 } else { 1 };
        let aperture = u64::from(timing & 255).max(3);
        let delay = if aperture <= 6 { 1 } else { 2 }; // half ADC periods
        let sample = ((2 * aperture - delay) * divider).div_ceil(2);
        let total = (aperture + 10 * u64::from((timing >> 9) & 3).max(1)) * divider;
        self.phase = Phase::Sampling {
            evaluation: total - sample,
        };
        self.due = now.saturating_add(sample);
        r.put(MSR, START | (channel << 9) | (r.word(BASE) & 0x20) | 4);
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        while self.due <= now && self.due != u64::MAX {
            let at = self.due;
            let index = self.remaining.trailing_zeros();
            match self.phase {
                Phase::Idle => break,
                Phase::Sampling { evaluation } => {
                    self.phase = Phase::Evaluating {
                        sample: self.inputs[index as usize].into(),
                    };
                    self.due = at.saturating_add(evaluation);
                    r.put(MSR, r.word(MSR) | 2);
                }
                Phase::Evaluating { sample } => {
                    compare_thresholds(r, 32 + index, sample);
                    let mcr = r.word(BASE);
                    let addr = DATA + 4 * index;
                    let unread = r.word(addr) & VALID != 0;
                    if !unread || mcr & OVERWRITE != 0 {
                        let result = if mcr & LEFT != 0 { sample << 6 } else { sample };
                        r.put(addr, VALID | result | if unread { OVERW } else { 0 });
                    }
                    r.put(PENDING, r.word(PENDING) | (1 << index));
                    if r.word(DMAE) & 1 != 0 {
                        self.dma |= r.word(DMAR1) & (1 << index)
                    }
                    self.remaining &= !(1 << index);
                    r.put(ISR, r.word(ISR) | EOC);
                    if self.remaining == 0 {
                        r.put(ISR, r.word(ISR) | ECH);
                        if mcr & START != 0 && mcr & POWER_DOWN == 0 {
                            self.start(r, at)
                        } else {
                            self.idle(r)
                        }
                    } else {
                        self.sample(r, at)
                    }
                    sync(r, irq);
                }
            }
        }
    }

    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
    ) -> bool {
        // [UNIMPLEMENTED ADC-03] Only internal software-triggered normal
        // chains. Accept initialization of inactive features. Enabling
        // triggers, injection or external channel sampling
        // goes through the standard unsupported-register path.
        match a - BASE {
            0 if v & !(OVERWRITE | LEFT | SCAN | START | DIRECT | 0x21) == 0 => {
                let old = r.word(BASE);
                let control = if old & POWER_DOWN == 0 {
                    (v & !DIRECT) | (old & DIRECT)
                } else {
                    v
                };
                if control & START != 0 && (old | control) & POWER_DOWN != 0 {
                    return false;
                }
                r.put(BASE, control);
                if self.remaining == 0 {
                    if control & START != 0 {
                        self.start(r, now)
                    } else {
                        self.idle(r)
                    }
                }
            }
            0x10 | 0x18 | 0x1c | 0x30 => r.put(a, r.word(a) & !v),
            0x20 if v & !3 == 0 => r.put(a, v),
            0x28 if v & !INTERNAL == 0 => r.put(a, v),
            0x34 => r.put(a, v & 0xff),
            0x50..=0x5c if v & (1 << 13) == 0 => r.put(a, v & (THREN | THRINV | 0x7f)),
            0x60..=0x6c => r.put(a, v & 0x03ff03ff),
            0x98 | 0x9c if v & 255 >= 3 && ((v >> 15) & 1) < ((v >> 9) & 3) => r.put(a, v & 0xb6ff),
            0xa8 if v & !INTERNAL == 0 && self.remaining == 0 => r.put(a, v),
            0x40 => {
                r.put(a, v & 3);
                if v & 1 == 0 {
                    self.dma = 0
                }
            }
            0x48 if v & !INTERNAL == 0 => {
                r.put(a, v);
                self.dma &= v;
            }
            0x2c | 0x4c | 0xac | 0xb8 | 0xbc | 0xc4 | 0xc8 if v == 0 => r.put(a, 0),
            _ => return false,
        }
        sync(r, irq);
        true
    }
}
