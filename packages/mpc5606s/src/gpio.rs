//! SIUL pin, parallel and masked port views share a single bank of latches.
//! [MODEL GPIO-01] Use the common 133-pad profile. A specific package can
//! implement fewer pads or fields. Pin mux electrical behavior is incomplete.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width::{self, *};
pub(crate) const SIUL: u32 = 0xc3f90000;
const ISR: u32 = SIUL + 0x14;
const ENABLE: u32 = SIUL + 0x18;
const RISING: u32 = SIUL + 0x28;
const FALLING: u32 = SIUL + 0x2c;
const PCR: u32 = SIUL + 0x40;
const OUTPUT: u32 = SIUL + 0x600;
const INPUT: u32 = SIUL + 0x800;
const COUNT: u32 = 133;
const EIRQ: [u8; 14] = [1, 8, 9, 16, 18, 27, 29, 71, 80, 86, 87, 98, 131, 132];

pub(crate) fn readable(a: u32, w: Width) -> bool {
    match a - SIUL {
        0x14 | 0x18 | 0x28 | 0x2c | 0x30 | 0x1080 => w == Word,
        0x40..=0x149 => {
            matches!(w, Half | Word)
                && a.is_multiple_of(w as u32)
                && a + w as u32 <= PCR + 2 * COUNT
        }
        0x500..=0x52b | 0x600..=0x687 | 0x800..=0x887 => true,
        0xc00..=0xc13 | 0xc40..=0xc53 | 0x1000..=0x103f => w == Word && a & 3 == 0,
        _ => false,
    }
}
fn sync_irq(r: &Registers, irq: &mut Interrupts) {
    let active = r.word(ISR) & r.word(ENABLE);
    for (vector, bits) in [(41, 0xff), (42, 0x3f00)] {
        if active & bits != 0 {
            irq.raise(vector)
        } else {
            irq.clear(vector)
        }
    }
}
fn update_bit(r: &mut Registers, addr: u32, mask: u32, high: bool) {
    r.put(
        addr,
        if high {
            r.word(addr) | mask
        } else {
            r.word(addr) & !mask
        },
    );
}
fn latch(r: &mut Registers, base: u32, pin: u32, high: bool) {
    if pin >= COUNT {
        return;
    }
    r.set(base + pin, Byte, high.into());
    let parallel = if base == INPUT { 0xc40 } else { 0xc00 };
    update_bit(
        r,
        SIUL + parallel + (pin / 32) * 4,
        1 << (31 - pin % 32),
        high,
    );
}
pub(crate) fn drive(r: &mut Registers, irq: &mut Interrupts, pin: u8, high: bool) {
    let n = u32::from(pin);
    if n >= COUNT || r.read(INPUT + n, Byte) == u32::from(high) {
        return;
    }
    latch(r, INPUT, n, high);
    if let Some(index) = EIRQ.iter().position(|p| *p == pin) {
        let edge = if high { RISING } else { FALLING };
        if r.word(edge) & (1 << index) != 0 {
            // [ASSUMPTION GPIO-02] Filter registers are retained, but eligible
            // external edges latch immediately without an analog delay.
            update_bit(r, ISR, 1 << index, true);
            sync_irq(r, irq);
        }
    }
}
pub(crate) fn write(r: &mut Registers, irq: &mut Interrupts, a: u32, w: Width, v: u32) -> bool {
    if (SIUL + 0xc80..=SIUL + 0xca0).contains(&a) && a & 3 == 0 && w == Word {
        let start = (a - SIUL - 0xc80) * 4;
        for i in 0..16 {
            if v & (1 << (31 - i)) != 0 {
                latch(r, OUTPUT, start + i, v & (1 << (15 - i)) != 0)
            }
        }
        return true;
    }
    if !readable(a, w) {
        return false;
    }
    match a - SIUL {
        0x14 => {
            r.put(ISR, r.word(ISR) & !v);
            sync_irq(r, irq)
        }
        0x18 | 0x28 | 0x2c | 0x30 => {
            r.put(a, v & 0x3fff);
            if a == ENABLE {
                sync_irq(r, irq)
            }
        }
        0x40..=0x149 => r.set(a, w, v & 0x6f2f6f2f),
        0x500..=0x52b => r.set(a, w, v & 0x0f0f0f0f),
        0x600..=0x687 => {
            for i in 0..w as u32 {
                let shift = (w as u32 - i - 1) * 8;
                latch(r, OUTPUT, a - OUTPUT + i, v & (1 << shift) != 0)
            }
        }
        0xc00..=0xc13 => {
            let start = (a - SIUL - 0xc00) * 8;
            for i in 0..32 {
                latch(r, OUTPUT, start + i, v & (1 << (31 - i)) != 0)
            }
        }
        0x1000..=0x103f | 0x1080 => r.put(a, v & 15),
        _ => return false,
    }
    true
}

pub(crate) fn output(r: &Registers, pin: u8) -> bool {
    let pin = u32::from(pin);
    pin < COUNT && r.half(PCR + pin * 2) & 0x0e00 == 0x0200 && r.read(OUTPUT + pin, Byte) & 1 != 0
}
