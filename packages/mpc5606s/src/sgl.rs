//! Digital sound generation logic, PXD10RM chapter 33. The two muxes
//! consume actual eMIOS channel outputs, independently of external pin mux.
//! The time base for control and duration is the system clock.
use crate::{emios::Emios, gpio::SIUL, interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xffe78000;
const MIX: u32 = 1 << 31;
const COUNT: u32 = 1 << 30;
const RUN: u32 = 1 << 29;
const PERIODIC: u32 = 1 << 28;
const CONTROL: u32 = COUNT | RUN | PERIODIC;
const ENABLE_IRQ: u32 = 1 << 27;
const STATUS: u32 = BASE + 16;
const NEVER: u64 = u64::MAX;

pub(super) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word && (BASE..=STATUS).contains(&a) && a & 3 == 0
}
pub(super) fn routed(r: &Registers, pad: u8) -> bool {
    let mode = match pad {
        0 | 86 => 3,
        40 | 98 => 2,
        _ => return false,
    };
    (r.half(SIUL + 0x40 + 2 * u32::from(pad)) >> 10) & 3 == mode
}

/// Post-mixer digital signal. Counts are since reset and independent of
/// the selected host pacing. High time is measured in reference ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signal {
    pub mode: u32,
    pub running: bool,
    pub gate: bool,
    pub high: bool,
    pub edges: u64,
    pub high_ticks: u64,
    pub completions: u64,
}

#[derive(Clone)]
pub(super) struct Sound {
    duration: u32,
    high: u32,
    low: u32,
    start: u64,
    end: u64,
    next_gate: u64,
    high_cycles: u64,
    low_cycles: u64,
    signal: Signal,
    high_since: u64,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            duration: 0,
            high: 0,
            low: 0,
            start: NEVER,
            end: NEVER,
            next_gate: NEVER,
            high_cycles: 0,
            low_cycles: 0,
            signal: Signal::default(),
            high_since: 0,
        }
    }
}
impl Sound {
    pub fn deadline(&self) -> u64 {
        self.start.min(self.end).min(self.next_gate)
    }
    pub fn signal(&self, at: u64) -> Signal {
        let mut s = self.signal;
        if s.high {
            s.high_ticks += at.saturating_sub(self.high_since);
        }
        s
    }
    pub fn high(&self) -> bool {
        self.signal.high
    }
    fn sync_irq(&self, r: &Registers, irq: &mut Interrupts) {
        if self.signal.mode & ENABLE_IRQ != 0 && r.word(STATUS) & 1 != 0 {
            irq.raise(183)
        } else {
            irq.clear(183)
        }
    }
    fn stop(&mut self) {
        self.start = NEVER;
        self.end = NEVER;
        self.next_gate = NEVER;
        self.signal.running = false;
        self.signal.gate = false;
    }
    pub fn write(&mut self, r: &mut Registers, irq: &mut Interrupts, a: u32, v: u32, now: u64) {
        match a - BASE {
            0 => {
                let mode = v & 0xf80f_fe0f;
                if (mode ^ self.signal.mode) & CONTROL != 0 {
                    self.stop();
                    if mode & (RUN | COUNT) != 0 {
                        self.start = now.saturating_add(1);
                    }
                }
                r.put(BASE, mode);
                self.signal.mode = mode;
            }
            // The three 32-bit load registers have zero readback.
            4 => self.duration = v,
            8 => self.high = v,
            12 => self.low = v,
            16 => r.put(STATUS, r.word(STATUS) & !(v & 1)),
            _ => unreachable!(),
        }
        self.sync_irq(r, irq);
    }
    fn begin(&mut self, at: u64) {
        let mode = self.signal.mode;
        let divider = 64 * u64::from(((mode >> 9) & 127) + 1);
        self.start = NEVER;
        self.signal.running = true;
        if mode & RUN == 0 {
            self.end = at.saturating_add(divider * u64::from(self.duration));
        }
        self.high_cycles = divider * u64::from(self.high);
        self.low_cycles = divider * u64::from(self.low);
        // [ASSUMPTION SGL-02] Latch reload values at activation. Zero
        // duration finishes immediately. A zero-length phase is skipped.
        let periodic = mode & PERIODIC != 0;
        self.signal.gate = !periodic || self.high_cycles != 0;
        if periodic && self.high_cycles != 0 && self.low_cycles != 0 {
            self.next_gate = at.saturating_add(self.high_cycles);
        }
    }
    pub fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        while self.deadline() <= now && self.deadline() != NEVER {
            let at = self.deadline();
            if at == self.start {
                self.begin(at);
            } else if at == self.end {
                self.stop();
                self.signal.completions += 1;
                r.put(STATUS, 1);
                self.sync_irq(r, irq);
            } else {
                self.signal.gate = !self.signal.gate;
                let length = if self.signal.gate {
                    self.high_cycles
                } else {
                    self.low_cycles
                };
                self.next_gate = at.saturating_add(length);
            }
        }
    }
    /// [MODEL SGL-01] Combinational digital mux. No analog filter, amplifier,
    /// speaker or playback. Resolve simultaneous channel changes once.
    pub fn sample(&mut self, emios: &Emios, at: u64) {
        let mode = self.signal.mode;
        let high = self.signal.gate
            && emios.pwm((mode & 15) as usize)
            && (mode & MIX == 0 || emios.pwm(((mode >> 16) & 15) as usize));
        if high != self.signal.high {
            self.signal.edges += 1;
            if high {
                self.high_since = at;
            } else {
                self.signal.high_ticks += at.saturating_sub(self.high_since);
            }
            self.signal.high = high;
        }
    }
}
