//! Processor port demand reads. PXD10RM §§17.4.3.2 and 17.4.4.
//! This is a timing model only. No bytes are stored here and no
//! instruction or memory access can be satisfied without the real bus.
use super::FLASH0;
use crate::registers::Registers;

const PFCR0: u32 = FLASH0 + 0x1c;
const PFCR1: u32 = FLASH0 + 0x20;
pub(super) fn initialize(r: &mut Registers) {
    r.put(PFCR0, 0x108593ed);
    r.put(PFCR1, 0x10858181);
}
pub(crate) fn config(r: &Registers) -> [u32; 2] {
    [r.word(PFCR0), r.word(PFCR1)]
}
pub(crate) fn set(r: &mut Registers, a: u32, v: u32) -> bool {
    let value = match a {
        PFCR0 => v,
        PFCR1 => v & 0xffff8181,
        _ => return false,
    };
    r.put(a, value);
    true
}
#[derive(Debug, Clone, Default)]
struct Bank {
    pages: [Option<u32>; 4],
}
impl Bank {
    #[inline]
    fn hit(&mut self, tag: u32, control: u32, instruction: bool) -> bool {
        let (start, end) = match (control >> 5 & 3, instruction) {
            (2, true) => (0, 2),
            (2, false) => (2, 4),
            (3, true) => (0, 3),
            (3, false) => (3, 4),
            _ => (0, 4),
        };
        if control & 1 == 0 {
            return false;
        }
        // Consecutive references to the hottest line already have
        // exactly the tags and replacement order we need.
        if self.pages[start] == Some(tag) {
            return true;
        }
        // Promote on a hit and shift only older entries. On a miss
        // the oldest element in the selected group is evicted.
        let mut carry = Some(tag);
        for item in &mut self.pages[start..end] {
            std::mem::swap(item, &mut carry);
            if carry == Some(tag) {
                return true;
            }
            if carry.is_none() {
                return false;
            }
        }
        false
    }
}

#[derive(Debug, Default, Clone)]
pub struct ReadBuffers {
    code: [Bank; 2],
    data: Option<u32>,
    config: [u32; 2],
}

impl ReadBuffers {
    pub(crate) fn invalidate(&mut self, bank: super::layout::Bank) {
        match bank {
            super::layout::Bank::Code0 => self.code[0] = Bank::default(),
            super::layout::Bank::Code1 => self.code[1] = Bank::default(),
            super::layout::Bank::Data => self.invalidate_data(),
        }
    }
    pub fn invalidate_data(&mut self) {
        self.data = None
    }
    #[inline]
    pub fn configure(&mut self, config: [u32; 2]) {
        if config == self.config {
            return;
        }
        // A revised buffer partition starts empty, as does a
        // disabled port. Timing fields alone keep the valid tags.
        if (config[0] ^ self.config[0]) & 0x61 != 0 {
            self.code = Default::default()
        }
        if config[1] & 1 == 0 {
            self.data = None
        }
        self.config = config;
    }
    /// None for a non-flash address. A hit has zero wait states.
    /// [ASSUMPTION CLOCK-05] Four demand-filled 16-byte entries
    /// per code bank. No speculative prefetch or port contention.
    #[inline]
    pub fn access(&mut self, address: u32, instruction: bool) -> Option<(bool, u32)> {
        let tag = address >> 4;
        let (hit, control) = match address {
            0..=0x000fffff => {
                let cfg = self.config[0];
                let bank = &mut self.code[(address >> 19) as usize];
                (bank.hit(tag, cfg, instruction), cfg)
            }
            0x00800000..=0x0080ffff => {
                let cfg = self.config[1];
                let hit = self.data == Some(tag);
                self.data = (cfg & 1 != 0).then_some(tag);
                (hit, cfg)
            }
            _ => return None,
        };
        Some((hit, if hit { 0 } else { control >> 17 & 31 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_banks_are_independent_lru_pages_and_data_has_one_holding_register() {
        let mut b = ReadBuffers::default();
        b.configure([0x108593ed, 0x10858181]);
        for p in [0, 16, 32] {
            assert_eq!(b.access(p, true), Some((false, 2)))
        }
        assert_eq!(b.access(14, true), Some((true, 0)));
        assert_eq!(b.access(48, true), Some((false, 2)));
        assert_eq!(b.access(16, true), Some((false, 2)));
        assert_eq!(b.access(0x80000, true), Some((false, 2)));
        assert_eq!(b.access(0x40, false), Some((false, 2)));
        assert_eq!(b.access(0x50, false), Some((false, 2)));
        assert_eq!(b.access(0x40, false), Some((false, 2)));
        assert_eq!(b.access(0x80000, true), Some((true, 0)));
        assert_eq!(b.access(0x800000, false), Some((false, 2)));
        assert_eq!(b.access(0x80000f, false), Some((true, 0)));
        assert_eq!(b.access(0x800010, false), Some((false, 2)));
        assert_eq!(b.access(0x800000, false), Some((false, 2)));
        assert_eq!(b.access(0x40000000, false), None);
    }
    #[test]
    fn changed_wait_count_preserves_tags_but_disabling_the_buffer_invalidates_them() {
        let mut b = ReadBuffers::default();
        b.configure([1 << 17 | 1, 0]);
        assert_eq!(b.access(0, true), Some((false, 1)));
        b.configure([3 << 17 | 1, 0]);
        assert_eq!(b.access(0, false), Some((true, 0)));
        assert_eq!(b.access(64, false), Some((false, 3)));
        b.configure([0, 0]);
        assert_eq!(b.access(0, true), Some((false, 0)));
        b.configure([3 << 17 | 1, 0]);
        assert_eq!(b.access(0, true), Some((false, 3)));
    }
}
