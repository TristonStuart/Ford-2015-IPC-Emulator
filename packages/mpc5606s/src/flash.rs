//! Idle Code Flash module configuration registers, PXD10RM §17.2.6.1.
//! [MODEL FLASH-01] The two-array profile uses documented idle geometry
//! and status. ECC generation, timing and program/erase cycles are pending.
pub(super) mod data;
pub(super) mod timing;
use crate::registers::Registers;

pub(crate) const FLASH0: u32 = 0xc3f88000;
pub(crate) const FLASH1: u32 = 0xc3fb0000;
const CLEARABLE: u32 = 0x8000c000;
const COMMANDS: u32 = 0x1f;

pub(crate) fn initialize(r: &mut Registers) {
    timing::initialize(r);
    data::initialize(r);
    r.put(FLASH0, 0x02200600);
    r.put(FLASH1, 0x02100600);
}

/// The two bus interface registers on bank 0 select the two
/// timing configurations. AIPS0 also mirrors the original block.
pub(crate) fn timing_register(a: u32) -> Option<u32> {
    match a {
        0xc3f8801c | 0xffe8801c => Some(FLASH0 + 0x1c),
        0xc3f88020 | 0xffe88020 => Some(FLASH0 + 0x20),
        _ => None,
    }
}

pub(crate) fn write(r: &mut Registers, a: u32, value: u32) -> bool {
    // Unsupported commands take the explicit model-gap path. Never
    // synthesize success by changing the read-only DONE/PEG status.
    if value & COMMANDS != 0 {
        return false;
    }
    r.put(a, r.word(a) & !(value & CLEARABLE));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_clear_does_not_overwrite_array_configuration() {
        let mut r = Registers::cold();
        let reset = r.word(FLASH0);
        r.put(FLASH0, reset | CLEARABLE);
        assert!(write(&mut r, FLASH0, 0x80008000));
        assert_eq!(r.word(FLASH0), reset | 0x4000);
        assert!(!write(&mut r, FLASH0, 1));
        assert_eq!(r.word(FLASH0), reset | 0x4000);
    }
}
