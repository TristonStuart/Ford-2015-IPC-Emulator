//! PXD10RM chapter 13. A timer opens an existing peripheral request,
//! never a synthetic software START. Four channels have trigger inputs.
use super::{ERQ, Engine, HRS, MUX};
use crate::registers::Registers;
use e200::Width;

impl Engine {
    pub fn request_line(&mut self, r: &mut Registers, source: u8, high: bool, now: u64) {
        let bit = 1u64 << source;
        if high == (self.lines & bit != 0) {
            return;
        }
        self.lines ^= bit;
        self.refresh(r, now);
    }
    pub(crate) fn set_mux_clock(&mut self, r: &mut Registers, running: bool, now: u64) {
        if self.mux_clock != running {
            self.mux_clock = running;
            self.refresh(r, now)
        }
    }
    pub(super) fn configure_mux(
        &mut self,
        r: &mut Registers,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) -> bool {
        let bytes = &v.to_be_bytes()[4 - w as usize..];
        // [UNIMPLEMENTED DMA-03] Unsupported request routings reach
        // coverage reporting. Reserved sources and zero disable requests.
        if bytes
            .iter()
            .any(|b| b & 128 != 0 && matches!(b & 63, 47..=50 | 53))
        {
            return false;
        }
        for (i, &value) in bytes.iter().enumerate() {
            let offset = a + i as u32;
            let n = offset - MUX;
            let value = u32::from(if n < 4 { value } else { value & !64 });
            if r.read(offset, Width::Byte) != value {
                self.gated &= !(1 << n);
                r.set(offset, Width::Byte, value);
            }
        }
        self.timer_routes = 0;
        for n in 0..16 {
            let cfg = r.read(MUX + n, Width::Byte);
            if cfg & 128 != 0 && matches!(cfg & 63, 15..=38) {
                self.timer_routes |= 1u64 << (cfg & 63)
            }
        }
        self.refresh(r, now);
        true
    }
    fn asserted(&self, channel: u32) -> bool {
        let source = channel & 63;
        self.mux_clock
            && channel & 128 != 0
            && matches!(source,1..=38|47..=51|53|56..=63)
            && self.lines & (1u64 << source) != 0
    }
    fn refresh(&mut self, r: &mut Registers, now: u64) {
        let mut value = 0;
        for n in 0..16 {
            let config = r.read(MUX + n, Width::Byte);
            if !self.asserted(config) {
                self.gated &= !(1 << n);
            } else if config & 64 == 0 || self.gated & (1 << n) != 0 {
                value |= 1 << n;
            }
        }
        r.put(HRS, value);
        self.schedule(r, now);
    }
    pub(crate) fn trigger(&mut self, r: &mut Registers, n: u32, now: u64) {
        // [MODEL DMA-07] PIT n maps to DMAMUX n. A grant is a
        // single latched level. Multiple edges before acceptance
        // coalesce. A withdrawn source drops an outstanding grant.
        let config = r.read(MUX + n, Width::Byte);
        if config & 64 != 0 && self.asserted(config) {
            self.gated |= 1 << n;
            r.put(HRS, r.word(HRS) | (1 << n));
            self.schedule(r, now)
        }
    }
    pub(super) fn accept_trigger(&mut self, r: &mut Registers, n: u8) {
        let bit = 1 << n;
        if r.word(HRS) & r.word(ERQ) & bit != 0 {
            let source = r.read(MUX + u32::from(n), Width::Byte) & 63;
            self.acknowledged |= (self.timer_routes | (1u64 << 51)) & (1u64 << source);
        }
        if self.gated & r.word(ERQ) & bit != 0 {
            self.gated &= !bit;
            r.put(HRS, r.word(HRS) & !bit);
        }
    }
}
