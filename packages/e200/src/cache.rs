//! Host-only decode memoization. Fetch the original bus halfwords on
//! every new issue. A held transfer remains in flight. Reuse an
//! operation only when all fetched bits match.
use crate::decode::{self, Instruction};
// A 4K direct-mapped table kept the measured benefit of a larger
// cache without multiplying the cost of a checkpoint.
const SLOTS: usize = 4096;
type Slot = Option<(u32, Instruction)>;
/// Optional host acceleration. It models no guest hardware cache.
/// An identical operation can be shared across PCs because decoding
/// does not compute any address-dependent branch destinations.
#[derive(Clone)]
pub struct DecodeCache(Box<[Slot]>);
impl Default for DecodeCache {
    fn default() -> Self {
        Self(vec![None; SLOTS].into_boxed_slice())
    }
}
impl DecodeCache {
    pub fn enabled(&self) -> bool {
        !self.0.is_empty()
    }
    pub fn set_enabled(&mut self, on: bool) {
        if on != self.enabled() {
            self.0 = if on {
                Self::default().0
            } else {
                Box::default()
            };
        }
    }
    #[inline(always)]
    pub(crate) fn lookup(&mut self, pc: u32, bits: u32, bytes: u8) -> Option<Instruction> {
        if !self.enabled() {
            return decode_word(bits, bytes);
        }
        let at = (pc as usize >> 1) & (SLOTS - 1);
        // The PC is an index hint only. All mixed-width long words have
        // a nonzero high halfword. A short key can never alias one.
        let slot = &mut self.0[at];
        if let Some((key, op)) = *slot
            && key == bits
        {
            return Some(op);
        }
        let op = decode_word(bits, bytes)?;
        *slot = Some((bits, op));
        Some(op)
    }
}

#[cold]
#[inline(never)]
pub(crate) fn decode_word(bits: u32, bytes: u8) -> Option<Instruction> {
    if bytes == 2 {
        decode::short(bits as u16)
    } else {
        decode::long(bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_first_halfword_and_repeated_collisions_match_the_uncached_decoder() {
        let mut table = DecodeCache::default();
        for high in 0..=u16::MAX {
            let pc = (u32::from(high) % 31) * 2;
            if decode::is_long(high) {
                for low in [0, 0xffff, high, high.rotate_left(5)] {
                    let word = u32::from(high) << 16 | u32::from(low);
                    let wanted = decode::long(word);
                    assert_eq!(table.lookup(pc, word, 4), wanted);
                    assert_eq!(table.lookup(pc + 8192, word, 4), wanted)
                }
            } else {
                let wanted = decode::short(high);
                assert_eq!(table.lookup(pc, high.into(), 2), wanted);
                assert_eq!(table.lookup(pc + 8192, high.into(), 2), wanted)
            }
        }
        table.set_enabled(false);
        assert!(!table.enabled());
        assert_eq!(table.lookup(0, 0x48f3, 2), decode::short(0x48f3));
        table.set_enabled(true);
        assert!(table.enabled());
    }
}
