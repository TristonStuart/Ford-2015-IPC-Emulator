use crate::{
    interrupts::Interrupts,
    registers::{DCU, Registers},
};
// [ASSUMPTION LCD-01] Two phases per scan. Fractional clocks are carried
// forward to avoid drift during long runs.
const CLOCKS: u64 = 64_000_000;
#[derive(Clone, Default)]
pub(crate) struct ScanClock {
    start: Option<u64>,
    phase: u64,
    pub scans: u64,
}
impl ScanClock {
    pub(crate) fn mode(&mut self, value: u32, now: u64) {
        if value & 3 == 0 {
            self.start = None
        } else if self.start.is_none() {
            self.start = Some(now);
            self.phase = 1
        }
    }
    pub(crate) fn deadline(&self) -> u64 {
        self.start
            .map(|t| t + self.phase * CLOCKS / 120)
            .unwrap_or(u64::MAX)
    }
    pub(crate) fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) -> bool {
        if now < self.deadline() {
            return false;
        }
        let draw = self.phase % 2 == 1;
        let flag = if draw { 0x4000 } else { 8 };
        self.phase += 1;
        r.put(DCU + 0x1ec, r.word(DCU + 0x1ec) | flag);
        if r.word(DCU + 0x1f0) & flag == 0 {
            irq.pulse(184)
        }
        if draw {
            self.scans += 1
        }
        draw
    }
}
