//! Reset Generation Module. PXD10RM §32.3.1, functional and destructive
//! status are adjacent 16-bit, write-one-to-clear latches.
use crate::{ResetCause, registers::Registers};
use e200::Width;
pub(crate) const FES: u32 = 0xc3fe4000;
pub(crate) const DES: u32 = FES + 2;
pub(crate) const POR: u32 = 0x8000;
pub(crate) const FERD: u32 = FES + 4;
pub(crate) const CHECKSTOP: u32 = 8;
const SOFTWARE: u32 = 4;
const WATCHDOG: u32 = 4;

pub(crate) fn latches(r: &Registers, cause: ResetCause) -> (u32, u32) {
    match cause {
        ResetCause::StandbyWake => (r.half(FES), r.half(DES)),
        ResetCause::Checkstop => (r.half(FES) | CHECKSTOP, r.half(DES)),
        ResetCause::WatchdogAccess | ResetCause::WatchdogExpired => (0, r.half(DES) | WATCHDOG),
        // [ASSUMPTION RESET-02] A host-requested functional reset is
        // represented by the same status as a guest software reset.
        ResetCause::Software | ResetCause::Host => (r.half(FES) | SOFTWARE, r.half(DES)),
    }
}

pub(crate) fn clear(r: &mut Registers, a: u32, w: Width, data: u32) {
    r.set(a, w, r.read(a, w) & !data)
}

// [MODEL RESET-03] RGM_FERD byte write-once latches survive functional
// resets. Model checkstop routing only. Alternate SAFE and IRQ handling
// for a disabled reset source is pending, so the CPU remains stopped.
#[derive(Default, Clone, Copy)]
pub(super) struct Disable {
    written: [bool; 2],
    value: u16,
}
impl Disable {
    pub fn restore(self, r: &mut Registers) {
        r.set(FERD, Width::Half, self.value.into());
    }
    pub fn write(&mut self, r: &mut Registers, a: u32, w: Width, value: u32) -> bool {
        let shift = (4 - (a - FERD) - w as u32) * 8;
        let bits = (value & w.mask()) << shift;
        if bits & !(CHECKSTOP << 16) != 0 {
            return false;
        }
        let lanes = w.mask() << shift;
        for i in 0..2 {
            if lanes & (0xff00_0000 >> (i * 8)) != 0 && !self.written[i] {
                self.written[i] = true;
                if i == 1 {
                    self.value = (bits >> 16) as u16;
                }
            }
        }
        self.restore(r);
        true
    }
}
