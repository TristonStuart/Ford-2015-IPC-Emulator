//! ADC0 registers and input signals. PXD10RM §5.3.1–5.3.6 and Table 5-5.
//! The board supplies analog input levels. Only the converter writes data
//! registers. Time in this module is counted in system clock periods.
mod conversion;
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
const INJECTED: u32 = BASE + 0xb8;
const DECODE_DELAY: u32 = BASE + 0xc4;
const EXIT_DELAY: u32 = BASE + 0xc8;
const DATA: u32 = BASE + 0x180;
const INTERNAL: u32 = 0x1fbff; // 32–41, 43–48 in the provisional device table.
const EXTERNAL: u32 = 0xff; // Table 5-5 lists CDR64 through CDR71.
const AVAILABLE: u64 = INTERNAL as u64 | ((EXTERNAL as u64) << 32);
const OVERWRITE: u32 = 1 << 31;
const LEFT: u32 = 1 << 30;
const SCAN: u32 = 1 << 29;
const LEVEL: u32 = 1 << 28;
const TRIGGER: u32 = 1 << 27;
const HIGH: u32 = 1 << 26;
// [ASSUMPTION ADC-10] Prefer device-specific §5.1.1 to figure 5-1,
// which instead labels PIT3. This routes only normal conversions.
pub(super) const TRIGGER_TIMER: usize = 2;
const START: u32 = 1 << 24;
const JABORT: u32 = 1 << 23; // MSR only
const JSTART: u32 = 1 << 20;
const ABORT_CHAIN: u32 = 1 << 7;
const ABORT: u32 = 1 << 6;
const AUTO_CLOCK: u32 = 1 << 5;
const DIRECT: u32 = 1 << 8;
const POWER_DOWN: u32 = 1;
const VALID: u32 = 1 << 19;
const OVERW: u32 = 1 << 18;
const RESULT_INJECTED: u32 = 1 << 16;
const JEOC: u32 = 8;
const JECH: u32 = 4;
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
    index < 40 && AVAILABLE & (1 << index) != 0
}
pub(super) fn data(a: u32) -> bool {
    (DATA..=DATA + 39 * 4).contains(&a) && supported((a - DATA) / 4)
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
    PowerUp,
    Decode,
    Sampling { evaluation: u64 },
    Evaluating { sample: u32 },
}
#[derive(Clone)]
pub(super) struct Adc {
    pub inputs: [u16; 40],
    // The low half covers channel IDs 32..63, the high half 64..95.
    // Keep the interrupted normal channel selected until it actually converts.
    normal: u64,
    injected: u64,
    edge_scan: bool,
    // Pulse release is in system periods, outside the converter gate.
    pub(super) fall_due: u64,
    dma: u64,
    phase: Phase,
    pub due: u64,
}
impl Default for Adc {
    fn default() -> Self {
        Self {
            inputs: [0; 40],
            normal: 0,
            injected: 0,
            edge_scan: false,
            fall_due: u64::MAX,
            dma: 0,
            phase: Phase::Idle,
            due: u64::MAX,
        }
    }
}
fn channels(r: &Registers, low: u32) -> u64 {
    (u64::from(r.word(low)) | (u64::from(r.word(low + 4)) << 32)) & AVAILABLE
}
fn sync(r: &Registers, irq: &mut Interrupts) {
    // [MODEL ADC-01] One ADC_EOC line. Use the channel mask for
    // individual conversions and the global enable for chain completion.
    let flags = r.word(ISR) & r.word(IMR);
    let channel_irq = flags & (EOC | JEOC) != 0 && channels(r, PENDING) & channels(r, CIMR) != 0;
    if flags & (ECH | JECH) != 0 || channel_irq {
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
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
    ) -> bool {
        // [UNIMPLEMENTED ADC-03] Injected triggers, reserved channel
        // selections, active mask changes and invalid timing go through
        // the coverage handler. No guest values are synthesized there in Strict.
        let available = if a & 4 == 0 { INTERNAL } else { EXTERNAL };
        match a - BASE {
            0 => {
                if !self.control(r, v, now) {
                    return false;
                }
            }
            0x10 | 0x18 | 0x1c | 0x30 => r.put(a, r.word(a) & !v),
            0x20 if v & !15 == 0 => r.put(a, v),
            0x28 | 0x2c if v & !available == 0 => r.put(a, v),
            0x34 => r.put(a, v & 0xff),
            0x50..=0x5c if v & (1 << 13) == 0 => r.put(a, v & (THREN | THRINV | 0x7f)),
            0x60..=0x6c => r.put(a, v & 0x03ff03ff),
            0x98 | 0x9c if v & 255 >= 3 && ((v >> 15) & 1) < ((v >> 9) & 3) => r.put(a, v & 0xb6ff),
            0xa8 | 0xac if v & !available == 0 && self.normal == 0 => r.put(a, v),
            0xb8 | 0xbc if v & !available == 0 && self.injected == 0 => r.put(a, v),
            0xc4 | 0xc8 => r.put(a, v & 0xff),
            0x40 => {
                r.put(a, v & 3);
                if v & 1 == 0 {
                    self.dma = 0
                }
            }
            0x48 | 0x4c if v & !available == 0 => {
                r.put(a, v);
                self.dma &= channels(r, DMAR1);
            }
            _ => return false,
        }
        sync(r, irq);
        true
    }
}
