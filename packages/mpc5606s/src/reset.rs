//! Reset Generation Module. PXD10RM §32.3.1, functional and destructive
//! status are adjacent 16-bit, write-one-to-clear latches.
use crate::{ResetCause, registers::Registers};
use e200::Width;
pub(crate) const FES: u32 = 0xc3fe4000;
pub(crate) const DES: u32 = FES + 2;
pub(crate) const POR: u32 = 0x8000;
const SOFTWARE: u32 = 4;
const WATCHDOG: u32 = 4;

pub(crate) fn latches(r: &Registers, cause: ResetCause) -> (u32, u32) {
    match cause {
        ResetCause::WatchdogAccess | ResetCause::WatchdogExpired => (0, r.half(DES) | WATCHDOG),
        // [ASSUMPTION RESET-02] A host-requested functional reset is
        // represented by the same status as a guest software reset.
        ResetCause::Software | ResetCause::Host => (r.half(FES) | SOFTWARE, r.half(DES)),
    }
}

pub(crate) fn clear(r: &mut Registers, a: u32, w: Width, data: u32) {
    r.set(a, w, r.read(a, w) & !data)
}
