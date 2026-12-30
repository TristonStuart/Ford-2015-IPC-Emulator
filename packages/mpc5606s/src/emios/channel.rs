//! Unified channel counter and comparator. See PXD10RM §9.5.1.1.5.
//! Software writes A2/B2 during a period. The running comparators see A1/B1.
use super::{ChannelState, Clock};
use crate::REFERENCE_HZ;
use std::collections::VecDeque;

pub(super) const FLAG: u32 = 1;
pub(super) const FEN: u32 = 1 << 17;
pub(super) const DMA: u32 = 1 << 24;
const OUTPUT: u32 = 2;
const INPUT: u32 = 4;
const OVERFLOW: u32 = 1 << 15;
const OVERRUN: u32 = 1 << 31;
const POLARITY: u32 = 1 << 7;
const EDGE: u32 = 1 << 8;
const FORCE_B: u32 = 1 << 12;
const FORCE_A: u32 = 1 << 13;
const PRESCALE_ENABLE: u32 = 1 << 25;
const PWM_B: u32 = 0x58;
const PWM_AB: u32 = 0x5a;
const MODE: u32 = 0x7f;
const NEVER: u64 = u64::MAX;

#[derive(Default, Clone, Copy)]
struct Compare {
    a: u16,
    b: u16,
}
#[derive(Clone)]
struct Transition {
    at: u64,
    level: bool,
    flag: bool,
}

#[derive(Clone, Default)]
pub(super) struct Channel {
    pub control: u32,
    pub status: u32,
    active: Compare,
    buffer: Compare,
    counter: u16,
    // The fractional part is in source Hz * reference ticks. One counter
    // increment consumes REFERENCE_HZ * global divisor * channel divisor.
    at: u64,
    fraction: u64,
    rate: u32,
    divisor: u32,
    transitions: VecDeque<Transition>,
    periods: u64,
    pub invalid_reloads: u64,
    edges: u64,
}
impl Channel {
    fn polarity(&self) -> bool {
        self.control & POLARITY != 0
    }
    pub fn mode(&self) -> u32 {
        self.control & MODE
    }
    pub fn pwm(&self) -> bool {
        matches!(self.mode(), PWM_B | PWM_AB)
    }
    pub fn high(&self) -> bool {
        self.status & OUTPUT != 0
    }
    fn drive(&mut self, high: bool) {
        if high != self.high() {
            self.status ^= OUTPUT;
            self.edges += 1;
        }
    }
    fn flag(&mut self) {
        if self.status & FLAG != 0 {
            self.status |= OVERRUN
        }
        self.status |= FLAG;
    }
    pub fn input(&mut self, high: bool, enabled: bool) {
        if high != (self.status & INPUT != 0) {
            self.status ^= INPUT;
            if enabled && self.mode() == 0 && self.control & EDGE == 0 && self.polarity() == high {
                self.flag()
            }
        }
    }
    pub fn set_clock(&mut self, clock: Clock, now: u64) {
        let rate = if self.pwm() && self.active.b >= 2 && self.control & PRESCALE_ENABLE != 0 {
            clock.hz
        } else {
            0
        };
        let divisor = clock.divisor * (((self.control >> 26) & 3) + 1);
        if self.rate != rate || self.divisor != divisor {
            self.rate = rate;
            self.divisor = divisor;
            self.at = now;
            self.fraction = 0;
        }
    }
    fn period(&self) -> u64 {
        REFERENCE_HZ * u64::from(self.divisor)
    }
    fn elapsed(&self, now: u64) -> u128 {
        u128::from(now.saturating_sub(self.at)) * u128::from(self.rate) + u128::from(self.fraction)
    }
    fn count_at(&self, now: u64) -> u16 {
        if self.rate == 0 {
            return self.counter;
        }
        self.counter
            .wrapping_add((self.elapsed(now) / u128::from(self.period())) as u16)
    }
    // [MODEL EMIOS-05] Count until the current comparator value is *left*. A normal cycle
    // runs 1..=B. Counter zero is the initial GPIO preload, never a duty edge.
    fn distance(&self) -> u64 {
        let target = if self.counter > self.active.b {
            u16::MAX
        } else if self.active.a != 0 && self.counter <= self.active.a {
            self.active.a.min(self.active.b)
        } else {
            self.active.b
        };
        u64::from(target - self.counter) + 1
    }
    fn edge_time(&self, steps: u64) -> u64 {
        let units = u128::from(steps) * u128::from(self.period()) - u128::from(self.fraction);
        self.at
            .saturating_add(u64::try_from(units.div_ceil(u128::from(self.rate))).unwrap_or(NEVER))
    }
    pub fn deadline(&self) -> u64 {
        let pending = self.transitions.front().map_or(NEVER, |tr| tr.at);
        if self.rate == 0 {
            pending
        } else {
            pending.min(self.edge_time(self.distance()))
        }
    }
    fn boundary(&mut self, hold: bool) {
        self.counter = 1;
        if !hold {
            self.active = self.buffer;
            // [MODEL EMIOS-06] Only an invalid active B1 value has
            // unpredictable behavior. Do not invent a period. Hold the
            // previous level, stop this counter and expose the incident.
            if self.active.b < 2 {
                self.rate = 0;
                self.invalid_reloads += 1;
            }
        }
    }
    fn deliver(&mut self, now: u64) {
        while self.transitions.front().is_some_and(|tr| tr.at <= now) {
            let tr = self.transitions.pop_front().unwrap();
            self.drive(tr.level);
            if tr.flag {
                self.flag()
            }
        }
    }
    pub fn advance(&mut self, now: u64, hold: bool, delay: u64) {
        if self.rate != 0 && now > self.at {
            let elapsed = self.elapsed(now);
            let steps = (elapsed / u128::from(self.period())) as u64;
            let mut used = 0;
            while steps - used >= self.distance() {
                used += self.distance();
                let at = self.edge_time(used);
                self.deliver(at);
                let b = self.active.b;
                let a = self.active.a;
                let is_b = self.counter <= b && (a == 0 || a >= b || self.counter > a);
                if self.counter > b {
                    self.counter = 1;
                    self.status |= OVERFLOW;
                    continue;
                }
                if is_b {
                    self.periods += 1;
                    self.boundary(hold);
                    if self.rate == 0 {
                        self.at = now;
                        self.fraction = 0;
                        self.deliver(now);
                        return;
                    }
                } else {
                    self.counter = a + 1;
                }
                // A==0 masks the new period's leading edge. A>=B gives
                // precedence to the B match. Both polarities use this rule.
                let level = self.polarity() ^ (is_b && self.active.a != 0);
                self.transitions.push_back(Transition {
                    at: at.saturating_add(delay),
                    level,
                    flag: is_b || self.mode() == PWM_AB,
                });
            }
            self.counter = self.counter.wrapping_add((steps - used) as u16);
            self.at = now;
            self.fraction = (elapsed % u128::from(self.period())) as u64;
        }
        self.deliver(now);
    }
    fn control(&mut self, value: u32, number: u8, hold: bool) -> bool {
        let mode = value & MODE;
        // [UNIMPLEMENTED EMIOS-01] No shared-counter, capture or other
        // compare modes, input filters or disable feedback
        // yet. Reject these before modifying the active channel.
        if !matches!(mode, 0 | 1 | PWM_B | PWM_AB)
            || value & (1 << 30 | 0x78_0000) != 0
            || (mode > 1 && (number < 16 || self.active.b < 2))
        {
            return false;
        }
        let previous = self.mode();
        self.control = value & 0xff7e_07ff;
        if previous != mode {
            self.transitions.clear();
        }
        if mode <= 1 {
            if previous > 1 {
                self.counter = 0;
            }
            self.drive(mode == 1 && self.polarity());
        } else {
            if previous <= 1 {
                self.drive(self.polarity());
            }
            // FORCMA/B are strobes. Software never reads back a set bit.
            // A forced match does not set FLAG or count a completed period.
            // [MODEL EMIOS-05] Apply software strobes immediately, with B
            // priority if both are requested. Natural matches are delayed.
            if value & FORCE_B != 0 {
                self.boundary(hold);
                if self.active.b >= 2 {
                    self.drive(!self.polarity())
                }
            } else if value & FORCE_A != 0 {
                self.drive(self.polarity());
            }
        }
        true
    }
    pub fn write(&mut self, number: u8, offset: u32, value: u32, hold: bool) -> bool {
        match offset {
            0 => {
                self.buffer.a = value as u16;
                if !self.pwm() {
                    self.active.a = self.buffer.a;
                }
            }
            4 => {
                // Table 9-13. In OPWFMB this is a B2 write. While
                // stopped, firmware can clear B2 then leave PWM without
                // ever transferring the new value into B1.
                self.buffer.b = value as u16;
                if !self.pwm() {
                    self.active.b = self.buffer.b;
                }
            }
            8 => {
                if !self.pwm() {
                    self.counter = value as u16;
                }
            }
            12 => return self.control(value, number, hold),
            16 => {
                self.status &= !(value & (OVERRUN | OVERFLOW | FLAG));
                if value & FLAG != 0 {
                    self.status &= !OVERRUN;
                }
            }
            20 if !self.pwm() => self.buffer.a = value as u16,
            20 => return false,
            _ => unreachable!(),
        }
        true
    }
    pub fn read(&self, offset: u32, now: u64) -> u32 {
        match offset {
            0 => u32::from(self.active.a),
            4 => u32::from(self.active.b),
            8 => u32::from(self.count_at(now)),
            12 => self.control,
            16 => self.status,
            20 => u32::from(self.buffer.a),
            _ => unreachable!(),
        }
    }
    pub fn state(&self, now: u64) -> ChannelState {
        ChannelState {
            mode: self.mode() as u8,
            control: self.control,
            status: self.status,
            counter: self.count_at(now),
            a: self.active.a,
            b: self.active.b,
            pending_a: self.buffer.a,
            pending_b: self.buffer.b,
            source_hz: self.rate,
            divisor: self.divisor,
            periods: self.periods,
            invalid_reloads: self.invalid_reloads,
            edges: self.edges,
            high: self.high(),
        }
    }
}
