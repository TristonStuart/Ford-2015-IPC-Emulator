//! Cursor and optional transfer tables on the color panel.
use super::{
    Scanout,
    blend::{Color, rgb},
};

pub(super) fn cursor(bus: &impl Scanout, rgba: &mut [u8], width: usize, height: usize) {
    let ctrl = bus.register(0x1c8);
    if ctrl >> 31 == 0 || !bus.cursor_visible() {
        return;
    }
    let pair = |v: u32| ((v & 1023) as usize, (v >> 16 & 1023) as usize);
    let (w, h) = pair(bus.register(0x1c0));
    let (x, y) = pair(bus.register(0x1c4));
    let words = w.div_ceil(32);
    if words * h > 256 || x + w > width || y + h > height {
        return;
    }
    let ink = rgb(ctrl);
    for row in 0..h {
        for n in 0..words {
            let bits = bus.register(0x400 + (row * words + n) as u32 * 4);
            for bit in 0..(w - 32 * n).min(32) {
                if bits & (1 << bit) != 0 {
                    let p = 4 * ((row + y) * width + x + 32 * n + bit);
                    rgba[p..p + 3].copy_from_slice(&ink)
                }
            }
        }
    }
}

pub(super) fn output(bus: &impl Scanout, mode: u32, rgba: &mut [u8], mut bg: Color) -> Color {
    let gamma = mode & 4 != 0;
    let negative = bus.register(0x1e4) & 32 != 0;
    if !gamma && !negative {
        return bg;
    }
    // Convert once per possible component value, rather than reading a
    // register per pixel. Negation is at the output, after the table.
    for (i, c) in bg.iter_mut().enumerate() {
        let table: [u8; 256] = std::array::from_fn(|n| {
            let value = if gamma {
                bus.register(0x800 + i as u32 * 0x400 + n as u32 * 4) as u8
            } else {
                n as u8
            };
            if negative { !value } else { value }
        });
        *c = table[*c as usize];
        for p in rgba.as_chunks_mut::<4>().0 {
            p[i] = table[p[i] as usize]
        }
    }
    bg
}
