//! Validate descriptors at the programming boundary. Status is sticky,
//! but a corrected descriptor can display on the very next frame.
use super::registers::ERR;
use crate::registers::{DCU, Registers};

#[derive(Clone, Default)]
pub(crate) struct Selection {
    pub invalid: u16,
    pub cursor: bool,
    blink: u32,
    phase: u32,
}

fn valid_layer(r: &Registers, layer: u32) -> bool {
    let base = DCU + 28 * layer;
    let ctrl = r.word(base + 12);
    if ctrl >> 31 == 0 {
        return true;
    }
    let width = r.word(base) & 4095;
    let height = r.word(base) >> 16 & 1023;
    // Table 12-53. Internal tiles always use direct-color words.
    let multiple = match ctrl >> 16 & 15 {
        _ if ctrl & 0x60000000 == 0x60000000 => 1,
        0 | 1 => 16,
        2 | 7 | 9 => 8,
        3 | 5 | 8 | 10 => 4,
        4 | 11 | 12 => 2,
        6 => 1,
        _ => return false,
    };
    if width == 0 || height == 0 || !width.is_multiple_of(multiple) {
        return false;
    }
    if ctrl & 0x40000000 != 0 {
        let tile = r.word(base + 24);
        let tw = (tile & 255) * 16;
        let th = tile >> 16 & 1023;
        if tw == 0 || th == 0 || tw > width || th > height {
            return false;
        }
        if ctrl & 0x20000000 != 0 {
            let first = ctrl >> 4 & 2047;
            return first + tw * th <= 2048;
        }
    }
    true
}

impl Selection {
    pub(super) fn latch(&mut self, r: &mut Registers) {
        self.invalid = 0;
        self.cursor = false;
        if r.word(DCU + 0x1d0) & 3 != 1 {
            self.phase = 0;
            return;
        }
        for layer in 0..16 {
            if !valid_layer(r, layer) {
                self.invalid |= 1 << layer
            }
        }
        let mut errors = u32::from(self.invalid);
        if r.word(DCU + 0x1c8) >> 31 != 0 {
            let pair = |v: u32| (v & 1023, v >> 16 & 1023);
            let (w, h) = pair(r.word(DCU + 0x1c0));
            let (x, y) = pair(r.word(DCU + 0x1c4));
            let panel = r.word(DCU + 0x1d8);
            if w == 0
                || h == 0
                || w.div_ceil(32) * h > 256
                || x + w > (panel & 255) * 16
                || y + h > panel >> 16
            {
                self.phase = 0;
                errors |= 1 << 18;
            } else {
                self.cursor = self.blink(r.word(DCU + 0x1cc));
            }
        } else {
            self.phase = 0
        }
        r.put(DCU + ERR, r.word(DCU + ERR) | errors);
    }

    fn blink(&mut self, value: u32) -> bool {
        if value != self.blink {
            self.phase = 0;
            self.blink = value
        }
        let on = value & 255;
        let off = value >> 16 & 255;
        // [ASSUMPTION LCD-05] Start with the on interval after the
        // first latch or a change. An empty period is steady on.
        if value & 256 == 0 || on + off == 0 {
            return true;
        }
        let visible = self.phase < on;
        self.phase = (self.phase + 1) % (on + off);
        visible
    }
}
