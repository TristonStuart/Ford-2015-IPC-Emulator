//! Error correction status module. PXD10RM Tables 16-6, 17-67 and
//! 21-10. Only the miscellaneous flash notification path is modeled.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;

pub(super) const MIR: u32 = 0xfff4_001f;
use crate::FlashBank;
const VECTOR: u16 = 9;

fn set(r: &mut Registers, irq: &mut Interrupts, v: u32) {
    r.set(MIR, Width::Byte, v);
    if v & 0xf0 != 0 {
        irq.raise(VECTOR)
    } else {
        irq.clear(VECTOR)
    }
}
pub(super) fn notify_flash(r: &mut Registers, irq: &mut Interrupts, bank: FlashBank, abort: bool) {
    let old = r.read(MIR, Width::Byte);
    let bit = match (bank, abort) {
        (FlashBank::Data, true) => 0x20,
        (FlashBank::Data, false) => 0x10,
        (_, true) => 0x80,
        (_, false) => 0x40,
    };
    set(r, irq, old | bit)
}
pub(super) fn clear(r: &mut Registers, irq: &mut Interrupts, v: u32) {
    set(r, irq, r.read(MIR, Width::Byte) & !v)
}
