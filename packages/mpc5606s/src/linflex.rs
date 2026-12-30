//! LINFlex reset, mode control and slave receive buffers. PXD10RM ch. 23.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) const BASE: u32 = 0xffe40000;
const SECOND: u32 = BASE + 0x4000;
const MASTER: u32 = 0x10;
const SLEEP: u32 = 2;
const INIT: u32 = 1;
const DRF: u32 = 4;
const RMB: u32 = 1 << 9;

pub(super) fn absent_filter(a: u32, w: Width) -> bool {
    (SECOND + 0x40..SECOND + 0x8c).contains(&a) && a.is_multiple_of(w as u32)
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    let reg = a & 0x3fff;
    (BASE..SECOND + 0x4000).contains(&a)
        && (a & 3) + w as u32 <= 4
        && (reg < 0x40 || (a < SECOND && reg < 0x8c))
        && (!(0x38..0x40).contains(&reg) || w == Width::Word)
}
pub(super) fn initialize(r: &mut Registers) {
    for (base, ctl, timeout, ctl2) in [(BASE, 0x82, 0xe2c, 0x6000), (SECOND, 0x92, 0xe1c, 0x4000)] {
        r.put(base, ctl);
        r.put(base + 8, 0x40);
        r.put(base + 0x1c, 0xffff);
        r.put(base + 0x20, timeout);
        r.put(base + 0x30, ctl2);
    }
}
fn sync(r: &Registers, irq: &mut Interrupts, base: u32) {
    let first = if base == BASE { 79 } else { 99 };
    let status = r.word(base + 8) & r.word(base + 4);
    if status & (DRF | 1) != 0 {
        irq.raise(first)
    } else {
        irq.clear(first)
    }
    if status & 2 != 0 {
        irq.raise(first + 1)
    } else {
        irq.clear(first + 1)
    }
    if r.word(base + 12) & r.word(base + 4) & 0xf980 != 0 {
        irq.raise(first + 2)
    } else {
        irq.clear(first + 2)
    }
}
pub(super) fn write(r: &mut Registers, irq: &mut Interrupts, a: u32, w: Width, v: u32) -> bool {
    let p = a & !3;
    let b = a & !0x3fff;
    let old = r.word(p);
    let shift = 8 * (4 - (a & 3) - w as u32);
    let data = (v & w.mask()) << shift;
    let next = (old & !(w.mask() << shift)) | data;
    let init = r.word(b) & INIT != 0;
    // [UNIMPLEMENTED LIN-01] No external transmitter, UART data stream
    // or header engine. The second module has no slave-filter registers.
    let value = match p - b {
        0 => {
            let programmable = if init { 0xffff } else { 3 };
            let ctl = (old & !programmable)
                | (next & programmable)
                | if b == SECOND { MASTER } else { 0 };
            let state = if ctl & INIT != 0 {
                1
            } else if ctl & SLEEP != 0 {
                0
            } else {
                2
            };
            let status = if state == 1 {
                0x40
            } else {
                r.word(b + 8) & 0x2ff
            };
            r.put(b + 8, status | (state << 12));
            ctl
        }
        4 => next & 0xf9ff,
        8 => old & !(data & 0x23f),
        12 => old & !(data & 0xff81),
        16 if init => next & 0x6c3f,
        16 => old,
        20 => old & !(data & 0xffa7),
        24 => (next & 0x700) | (old & 255),
        28 => next & 65535,
        32 => next & 0xf7f,
        36 => next & 15,
        40 => next & 8191,
        44 => {
            if r.word(b) & 0x8000 != 0 {
                next & 255
            } else {
                old
            }
        }
        48 => {
            if data & 0x1500 != 0 {
                return false;
            }
            if data & 0x800 != 0 {
                r.put(b + 8, r.word(b + 8) & !(RMB | DRF));
            }
            if init {
                next & if b == SECOND { 0x4000 } else { 0x6000 }
            } else {
                old
            }
        }
        52 => next & 0xff3f,
        56 | 60 if r.word(b + 16) & 1 == 0 => next,
        56 | 60 => return false,
        64 => next & 65535,
        68 => old,
        72 => next & 255,
        _ => next & 0x1f3f,
    };
    r.put(p, value);
    sync(r, irq, b);
    true
}
pub(super) fn baud(r: &Registers, index: usize, clock: u32) -> Option<u32> {
    if index > 1 {
        return None;
    }
    let b = BASE + 0x4000 * index as u32;
    let divider = 16 * r.word(b + 40) + r.word(b + 36);
    if divider < 24 {
        None
    } else {
        Some(clock / divider)
    }
}
/// [MODEL LIN-02] Inject one complete, parity and checksum verified slave
/// frame. This helper does not synthesize traffic during startup.
pub(super) fn accept(r: &mut Registers, irq: &mut Interrupts, id: u8, bytes: &[u8]) -> bool {
    if id >= 64
        || bytes.is_empty()
        || bytes.len() > 8
        || r.word(BASE) & (INIT | SLEEP | MASTER) != 0
        || r.word(BASE + 16) & 1 != 0
        || r.word(BASE + 40) == 0
    {
        return false;
    }
    for n in 0..16 {
        let masked = r.word(BASE + 72) & (1 << (n / 2)) != 0;
        if masked && n % 2 != 0 || r.word(BASE + 64) & (1 << n) == 0 {
            continue;
        }
        let a = BASE + 76 + 4 * n;
        let cfg = r.word(a);
        let mask = if masked { r.word(a + 4) & 63 } else { 63 };
        if (u32::from(id) ^ cfg) & mask != 0
            || cfg & 512 != 0
            || bytes.len() != ((cfg >> 10) & 7) as usize + 1
        {
            continue;
        }
        if r.word(BASE + 8) & RMB != 0 {
            r.put(BASE + 12, r.word(BASE + 12) | 0x80);
        }
        for (i, byte) in bytes.iter().enumerate() {
            r.set(BASE + 56 + (i as u32 ^ 3), Width::Byte, u32::from(*byte));
        }
        r.put(BASE + 52, (cfg & 0x1f00) | u32::from(id));
        r.put(BASE + 68, n + 1);
        r.put(BASE + 8, r.word(BASE + 8) | DRF | RMB);
        sync(r, irq, BASE);
        return true;
    }
    false
}
