//! FlexCAN bus-off observation, PXD10RM 18.3.4.2 and 18.3.4.7.
//! While disconnected the controller still samples the physical wire.
//! A pause between frames is only part of that observation. An ACK
//! delimiter, EOF and intermission can also complete an idle sequence.
use super::*;
const GROUPS: u8 = 128;
const WIDTH: u8 = 11;
pub(super) const MANUAL: u32 = 1 << 6;

/// Allocate waveform storage only for a controller in bus-off.
/// The delivery timer retains the original frame's timing. Sampling
/// uses the local clock so a rate mismatch can change the result.
#[derive(Clone)]
pub(super) struct Recovery {
    levels: Vec<bool>,
    origin: u64,
    rate: u32,
    samples: u64,
    pub due: u64,
    pub groups: u8,
    consecutive: u8,
    pub manual: bool,
}

impl Recovery {
    pub fn new(tx: Transmission, now: u64, rate: u32, ctrl: u32) -> Self {
        let mut state = Self {
            levels: tx.wire_levels(),
            origin: now,
            rate,
            samples: 0,
            due: NEVER,
            groups: 0,
            consecutive: 0,
            manual: ctrl & MANUAL != 0,
        };
        state.schedule();
        state
    }
    pub fn observe(&mut self, tx: Transmission) {
        self.levels = tx.wire_levels()
    }
    fn schedule(&mut self) {
        self.due = if self.rate == 0 || self.manual && self.groups == GROUPS {
            NEVER
        } else {
            self.origin
                .saturating_add(((self.samples + 1) * REFERENCE_HZ).div_ceil(self.rate.into()))
        }
    }
    /// [ASSUMPTION CAN-10] A clock loss or rate change discards
    /// only the incomplete sequence and restarts sample phase.
    pub fn clock(&mut self, now: u64, rate: u32) {
        if self.rate != rate {
            self.rate = rate;
            self.origin = now;
            self.samples = 0;
            self.consecutive = 0;
            self.schedule()
        }
    }
    pub fn control(&mut self, now: u64, ctrl: u32) {
        // Once released, setting BOFF_REC again can affect only a
        // future bus-off. Late release requires a fresh idle sequence.
        if self.manual && ctrl & MANUAL == 0 {
            self.manual = false;
            if self.groups == GROUPS {
                self.origin = now;
                self.samples = 0;
                self.consecutive = 0;
                self.schedule()
            }
        }
    }
    /// One sample at the end of a local bit. The level immediately
    /// preceding that edge belongs to the finishing bit.
    pub fn sample(&mut self, tx: Option<Transmission>) -> bool {
        let recessive = tx.is_none_or(|tx| {
            let offset = self.due.saturating_sub(tx.start).saturating_sub(1);
            let bit = offset * u64::from(tx.rate) / REFERENCE_HZ;
            self.levels.get(bit as usize).copied().unwrap_or(true)
        });
        self.samples += 1;
        self.consecutive = if recessive { self.consecutive + 1 } else { 0 };
        if self.consecutive == WIDTH {
            self.consecutive = 0;
            self.groups = (self.groups + 1).min(GROUPS);
            if self.groups == GROUPS && !self.manual {
                return true;
            }
        }
        self.schedule();
        false
    }
}
