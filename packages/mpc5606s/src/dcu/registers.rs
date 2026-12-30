//! PXD10RM §12.3, §12.6. Big-endian register offsets here are relative
//! to the DCU. Vendor bit zero denotes the most significant bit.
use crate::{
    interrupts::Interrupts,
    registers::{DCU, Registers},
};
use e200::Width;

pub(super) const MODE: u32 = 0x1d0;
pub(super) const SIZE: u32 = 0x1d8;
pub(super) const H: u32 = 0x1dc;
pub(super) const V: u32 = 0x1e0;
pub(super) const THRESHOLD: u32 = 0x1e8;
pub(super) const STATUS: u32 = 0x1ec;
const MASK: u32 = 0x1f0;
pub(super) const DIV: u32 = 0x214;
pub(super) const ERR: u32 = 0x22c;
const ERR_MASK: u32 = 0x230;
const LOCK: u32 = 0x300;
pub(super) const SW_RESET: u32 = 1 << 31;

pub(crate) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word
        && a & 3 == 0
        && matches!(a.wrapping_sub(DCU),0..=0x2cc |0x300..=0x31c| 0x400..=0x13fc | 0x2000..=0x3ffc)
}

pub(crate) fn initialize(r: &mut Registers) {
    // Table 12-3 together with the field diagrams. INT_MASK[18:19]
    // is reserved. The mode diagram sets PDI_INTERPOL_EN at reset.
    for (offset, value) in [
        (MODE, 0x8000),
        (H, 0x00c01803),
        (V, 0x00c01803),
        (THRESHOLD, 0x780a),
        (MASK, 0x000f4fff),
        (DIV, 31),
        (0x228, 0x3ff),
        (ERR_MASK, 0x7ffff),
        (0x234, 0xff00ff00),
        (0x238, 0xff00ff00),
        (0x23c, 0x9512a254),
        (0x240, 0x03310000),
        (0x244, 0x06600f38),
        (0x248, 0x409),
    ] {
        r.put(DCU + offset, value)
    }
    for (i, color) in [
        0, 0x0000ff, 0x00ffff, 0x00ff00, 0xffff00, 0xff0000, 0xff00ff, 0xffffff,
    ]
    .into_iter()
    .enumerate()
    {
        r.put(DCU + 0x1f4 + i as u32 * 4, 0xff000000 | color);
    }
}

pub(super) fn reset(r: &mut Registers) {
    // A local DCU reset clears the registers only. HLB persists until
    // system reset, along with the locked SLB state. RAM is independent.
    let end = if r.word(DCU + LOCK) != 0 { LOCK } else { 0x320 };
    for a in (0..end).step_by(4) {
        r.put(DCU + a, 0)
    }
    initialize(r)
}

pub(super) fn pending(r: &Registers, irq: &mut Interrupts) {
    let sync = r.word(DCU + STATUS) & !r.word(DCU + MASK) & super::TIMING_FLAGS;
    let errors = r.word(DCU + ERR) & !r.word(DCU + ERR_MASK);
    for (vector, flags) in [(184, sync), (186, errors)] {
        if flags != 0 {
            irq.raise(vector)
        } else {
            irq.clear(vector)
        }
    }
}

fn locked(r: &Registers, offset: u32) -> bool {
    let (lock, bit) = match offset {
        0..=0x34 => {
            let field = offset % 28 / 4;
            (
                0x304 + 4 * (offset / 28),
                27 - field - if field >= 4 { 4 } else { 0 },
            )
        }
        SIZE => (0x30c, 27),
        H => (0x310, 27),
        V => (0x310, 26),
        0x1e4 => (0x314, 27),
        0x250 | 0x254 => (0x318, 27 - (offset - 0x250) / 4),
        0x258 | 0x25c => (0x31c, 27 - (offset - 0x258) / 4),
        _ => return false,
    };
    r.word(DCU + lock) & (1 << bit) != 0
}

/// [MODEL LCD-04] Fields without a device action stay as register
/// storage. No PDI source, runtime CRC or FIFO threshold generator yet.
pub(super) fn store(r: &mut Registers, a: u32, v: u32) {
    let offset = a - DCU;
    if locked(r, offset) {
        return;
    }
    let next = match offset {
        MODE => {
            let blend = match v >> 20 & 7 {
                n @ 2..=4 => n,
                _ => 2,
            };
            v & 0x000ffff7 | blend << 20
        }
        0..=0x1bc => match offset % 28 {
            0 | 4 => v & 0x03ff0fff,
            16 | 20 => v & 0xffffff,
            24 => v & 0x03ff00ff,
            _ => v,
        },
        0x1c0 | 0x1c4 => v & 0x03ff03ff,
        0x1c8 => v & 0x80ffffff,
        0x1cc => v & 0x00ff01ff,
        0x800..=0x13fc => v & 255,
        0x1d4 | 0x250..=0x2cc | 0x2000..=0x3ffc => v & 0xffffff,
        SIZE => v & 0x03ff00ff,
        H | V => v & (511 << 22 | 511 << 11 | 511),
        0x1e4 => v & 0x7ff,
        THRESHOLD => v & 0x3ffffff,
        STATUS | 0x224 | ERR => r.word(a) & !v,
        MASK => v & 0x000f4fff,
        DIV => v & 255,
        0x228 => v & 0x3ff,
        ERR_MASK => v & 0x7ffff,
        LOCK => r.word(a) | (v & 0x80000000),
        0x304..=0x31c => {
            if r.word(DCU + LOCK) != 0 {
                return;
            }
            // Write enables are four places above the associated locks.
            let bits = match offset {
                0x304 | 0x308 => 0x0f0e0000,
                0x30c | 0x314 => 0x08000000,
                _ => 0x0c000000,
            };
            let change = (v >> 4) & bits;
            r.word(a) & !change | v & change
        }
        _ => v,
    };
    r.put(a, next)
}
