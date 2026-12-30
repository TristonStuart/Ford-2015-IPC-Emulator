//! WKPU register and external edge model. See PXD10RM Tables 41-1 and 41-2.
//! [MODEL WK-01] Package-dependent channels are modeled as populated. The
//! analog input filter and pullups retain configuration without electrical delay.
mod receiver;
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
pub(super) use receiver::Receiver;

pub(super) const BASE: u32 = 0xc3f94000;
pub(super) const WISR: u32 = BASE + 0x14;
const IRER: u32 = BASE + 0x18;
const WRER: u32 = BASE + 0x1c;
const EXTERNAL: u32 = (1 << 19) - 1;
const PINS: [u8; 19] = [
    0, 17, 19, 20, 25, 26, 28, 30, 40, 70, 72, 73, 75, 76, 78, 81, 83, 109, 111,
];

pub(super) fn readable(a: u32, w: Width) -> bool {
    match a - BASE {
        0 | 0x14 | 0x18 | 0x1c | 0x28 | 0x2c | 0x30 | 0x34 => w == Width::Word,
        8..=11 => (a & 3) + w as u32 <= 4,
        _ => false,
    }
}
pub(super) fn sync(r: &Registers, irq: &mut Interrupts) {
    let asserted = r.word(WISR) & r.word(IRER);
    for (vector, mask) in [(46, 0x7f), (47, 0x3f80), (48, 0x7c000)] {
        if asserted & mask != 0 {
            irq.raise(vector)
        } else {
            irq.clear(vector)
        }
    }
}
pub(super) fn request(r: &Registers) -> bool {
    r.word(WISR) & (r.word(WRER) | 3 << 19) != 0
        || (r.word(BASE + 8) & 0x1000_0000 != 0 && r.word(BASE) & 0xc000_0000 != 0)
}
/// PXD10RM Table 41-1 and section 41.5.4. On-chip status is read-only
/// here. Only the RTC's own flag clears or disables its request.
pub(super) fn internal(r: &mut Registers, api: bool, rtc: bool) {
    r.put(
        WISR,
        r.word(WISR) & EXTERNAL | u32::from(api) << 19 | u32::from(rtc) << 20,
    )
}
pub(super) fn edge(r: &mut Registers, irq: &mut Interrupts, pin: u8, high: bool) {
    if let Some(index) = PINS.iter().position(|&n| n == pin) {
        let mask = 1 << index;
        let en = if high { BASE + 0x28 } else { BASE + 0x2c };
        if r.word(en) & mask != 0 {
            r.put(WISR, r.word(WISR) | mask);
            sync(r, irq);
        }
        if pin == 72 {
            // [UNIMPLEMENTED WK-02] NMI status and overrun are visible.
            // CPU exception delivery remains pending.
            let cfg = r.word(BASE + 8);
            if cfg & if high { 0x04000000 } else { 0x02000000 } != 0 {
                let flags = r.word(BASE);
                r.put(BASE, flags | 0x80000000 | ((flags & 0x80000000) >> 1));
            }
        }
    }
}
pub(super) fn write(r: &mut Registers, irq: &mut Interrupts, a: u32, w: Width, v: u32) -> bool {
    if !readable(a, w) {
        return false;
    }
    match a - BASE {
        0 => r.put(a, r.word(a) & !v),
        8..=11 => {
            if r.word(BASE + 8) & 0x80000000 == 0 {
                r.set(a, w, v);
                r.put(BASE + 8, r.word(BASE + 8) & 0xf7000000);
            }
        }
        0x14 => r.put(a, r.word(a) & !(v & EXTERNAL)),
        _ => r.put(a, v & EXTERNAL),
    }
    sync(r, irq);
    true
}
