//! FlexCAN bit clock and free-running timer. See PXD10RM tables 8-1,
//! 18-10 and section 18.4.8.4.
use super::*;
use crate::registers::CGM;

#[derive(Clone, Default)]
pub(super) struct Timer {
    value: u16,
    at: u64,
    pub rate: u32,
    remainder: u64,
}
impl Timer {
    fn elapsed(&self, now: u64) -> u128 {
        u128::from(now.saturating_sub(self.at)) * u128::from(self.rate) + u128::from(self.remainder)
    }
    pub fn at(&self, now: u64) -> u16 {
        self.value
            .wrapping_add((self.elapsed(now) / u128::from(REFERENCE_HZ)) as u16)
    }
    pub fn set(&mut self, v: u16, now: u64) {
        self.at = now;
        self.value = v;
        self.remainder = 0;
    }
    fn select(&mut self, rate: u32, now: u64) {
        if rate == self.rate {
            return;
        }
        self.value = self.at(now);
        self.remainder = (self.elapsed(now) % u128::from(REFERENCE_HZ)) as u64;
        self.at = now;
        self.rate = rate;
    }
}
impl Port {
    pub(crate) fn clock(&mut self, r: &Registers, sys: u32, osc: u32, now: u64) {
        let ctrl = r.word(self.base + 4);
        let div = r.word(CGM + 0x37c) >> 16 & 255;
        let source = if ctrl & 0x2000 == 0 {
            osc
        } else if div & 128 == 0 {
            0
        } else {
            sys / (1 + (div & 15))
        };
        let quanta = 4 + (ctrl & 7) + (ctrl >> 19 & 7) + (ctrl >> 16 & 7);
        let prescale = (ctrl >> 24) + 1;
        let rate = if r.word(self.base) & NOT_READY != 0 {
            0
        } else {
            source / prescale / quanta
        };
        if rate == 0 && self.wire.active().is_some() {
            self.link.interrupted = true;
        }
        if let Some(state) = &mut self.recovery {
            state.clock(now, rate);
        }
        self.timer.select(rate, now);
        if rate != 0 && self.pending_tx != 0 {
            self.request(now);
        }
    }
}
