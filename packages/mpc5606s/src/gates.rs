//! Peripheral time domains selected by ME_PCTL and ME_RUN_PC. PXD10RM
//! §25.4.6. Gate indices are the hardware PCTL byte numbers.
use crate::registers::{ME, Registers};
pub(super) const SPI: [usize; 3] = [4, 5, 10];
pub(super) const CAN: [usize; 2] = [16, 17];
pub(super) const MUX: usize = 23;
pub(super) const ADC: usize = 32;
pub(super) const I2C: [usize; 4] = [44, 45, 46, 47];
pub(super) const LIN: [usize; 2] = [48, 49];
pub(super) const GAUGE: usize = 56;
pub(super) const SAMPLER: usize = 60;
pub(super) const SEGMENT: usize = 61;
pub(super) const SOUND: usize = 62;
pub(super) const PANEL: usize = 63;
pub(super) const EMIOS: [usize; 2] = [72, 73];
pub(super) const RTC: usize = 91;
pub(super) const PIT_CLOCK: usize = 92;

/// A paused clock retains the last local count. On a running clock
/// offset instead holds the accumulated number of skipped source cycles.
#[derive(Clone, Copy, Default)]
pub(super) struct Line {
    pub enabled: bool,
    offset: u64,
}
impl Line {
    fn set(&mut self, enabled: bool, now: u64) {
        if self.enabled != enabled {
            self.offset = now.saturating_sub(self.offset);
            self.enabled = enabled;
        }
    }
    #[inline]
    pub(super) fn at(self, now: u64) -> u64 {
        if self.enabled {
            now.saturating_sub(self.offset)
        } else {
            self.offset
        }
    }
    #[inline]
    pub(super) fn due(self, local: u64) -> u64 {
        if self.enabled {
            local.saturating_add(self.offset)
        } else {
            u64::MAX
        }
    }
}

#[derive(Clone)]
pub(super) struct Gates {
    lines: [Line; 105],
    quad: Line,
}
impl Default for Gates {
    fn default() -> Self {
        Self {
            lines: [Line::default(); 105],
            quad: Line::default(),
        }
    }
}
impl std::ops::Index<usize> for Gates {
    type Output = Line;
    fn index(&self, n: usize) -> &Line {
        &self.lines[n]
    }
}
impl Gates {
    /// DRUN resets the PCTL enables. Keep the local timer origins
    /// when parking the two retained PD0 blocks at that boundary.
    pub(super) fn restore_backup(&mut self, old: [Line; 2], at: u64) {
        for (id, mut line) in [RTC, SAMPLER].into_iter().zip(old) {
            line.set(false, at);
            self.lines[id] = line
        }
    }
    // The QuadSPI block has a system-clocked SPI interface and a
    // separately timed flash command engine. Both share one PCTL entry.
    pub fn quad(&self) -> Line {
        self.quad
    }
    pub(super) fn latch(&mut self, r: &Registers, sys: u64, reference: u64) {
        // [ASSUMPTION MODE-03] Commit the policy at the completed
        // transition. No separate stop handshake. Register accesses
        // remain visible while counters and conversions are suspended.
        for &id in crate::mode_entry::PCTL {
            let bit = r.word(ME + 0x60 + 4 * (id / 32)) & (1 << (id % 32)) != 0;
            let i = id as usize;
            let tick = if matches!(i, RTC | SAMPLER) {
                reference
            } else {
                sys
            };
            self.lines[i].set(bit, tick);
            if i == SPI[2] {
                self.quad.set(bit, reference)
            }
        }
    }
}
