//! Error correction status module. PXD10RM Tables 16-6, 17-67 and
//! 21-10. Only the miscellaneous flash notification path is modeled.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;

pub(super) const MIR: u32 = 0xfff4_001f;
const ABORT_1: u32 = 0x20;
const STALL_1: u32 = 0x10;
const VECTOR: u16 = 9;

fn set(r: &mut Registers, irq: &mut Interrupts, v: u32) {
    r.set(MIR, Width::Byte, v);
    if v & 0xf0 != 0 {
        irq.raise(VECTOR)
    } else {
        irq.clear(VECTOR)
    }
}
pub(super) fn notify_data(r: &mut Registers, irq: &mut Interrupts, abort: bool) {
    let old = r.read(MIR, Width::Byte);
    set(r, irq, old | if abort { ABORT_1 } else { STALL_1 })
}
pub(super) fn clear(r: &mut Registers, irq: &mut Interrupts, v: u32) {
    set(r, irq, r.read(MIR, Width::Byte) & !v)
}
