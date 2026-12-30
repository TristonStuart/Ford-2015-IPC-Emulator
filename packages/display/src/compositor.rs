//! [MODEL LCD-03] FR33 layer clipping, indexed pixels, alpha, tiling,
//! chroma keying and priority. Unhandled encodings are counted as skipped.
use super::{
    Framebuffer, Scanout,
    blend::{Blend, Color, rgb},
    panel,
};
struct Layer<'a> {
    data: &'a [u8],
    stride: usize,
    bits: usize,
    format: u32,
    x: i32,
    y: i32,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    tw: usize,
    th: usize,
    blend: Blend,
    palette: Vec<Color>,
    internal: bool,
}
fn five(v: u16) -> u8 {
    let n = (v & 31) as u8;
    n << 3 | if n & 16 != 0 { 7 } else { 0 }
}
fn six(v: u16) -> u8 {
    let n = (v & 63) as u8;
    n << 2 | if n & 32 != 0 { 3 } else { 0 }
}
impl<'a> Layer<'a> {
    fn read(bus: &'a impl Scanout, i: u32, ctrl: u32, width: usize, height: usize) -> Option<Self> {
        let offset = i * 28;
        let dims = bus.register(offset);
        let xy = bus.register(offset + 4);
        let addr = bus.register(offset + 8);
        let tiles = bus.register(offset + 24);
        let w = (dims & 4095) as i32;
        let h = (dims >> 16 & 1023) as i32;
        let x = ((xy << 20) as i32) >> 20;
        let y = ((xy << 6) as i32) >> 22;
        let (x0, y0) = (x.max(0) as usize, y.max(0) as usize);
        let (x1, y1) = (
            (x + w).clamp(0, width as i32) as usize,
            (y + h).clamp(0, height as i32) as usize,
        );
        let (tw, th) = if ctrl & 0x40000000 != 0 {
            ((tiles as usize & 255) * 16, (tiles as usize >> 16) & 1023)
        } else {
            (w as usize, h as usize)
        };
        if x1 <= x0 || y1 <= y0 || tw == 0 || th == 0 || tw > w as usize || th > h as usize {
            return None;
        }
        let format = ctrl >> 16 & 15;
        let internal = ctrl & 0x60000000 == 0x60000000;
        let bits = if internal {
            32
        } else {
            match format {
                0..=3 => 1 << format,
                4 | 11 | 12 => 16,
                5 => 24,
                6 => 32,
                7 | 9 => 4,
                8 | 10 => 8,
                _ => return None,
            }
        };
        let stride = (tw * bits).div_ceil(8);
        let data = if internal {
            &[][..]
        } else {
            bus.pixels(addr)?.get(..stride * th)?
        };
        let entries = if internal {
            tw * th
        } else if format < 4 {
            1 << bits
        } else {
            0
        };
        let lut = (ctrl >> 4 & 2047) as usize;
        if lut + entries > 2048 {
            return None;
        }
        let palette = (lut..lut + entries)
            .map(|k| rgb(bus.register(0x2000 + 4 * k as u32)))
            .collect();
        Some(Self {
            data,
            stride,
            bits,
            format,
            x,
            y,
            x0,
            y0,
            x1,
            y1,
            tw,
            th,
            palette,
            internal,
            blend: Blend {
                mode: if internal {
                    ctrl & !0xf0000 | 0x50000
                } else {
                    ctrl
                },
                hi: rgb(bus.register(offset + 16)),
                lo: rgb(bus.register(offset + 20)),
                ink: rgb(bus.register(0x250 + 8 * i)),
                paper: rgb(bus.register(0x254 + 8 * i)),
            },
        })
    }
    fn sample(&self, row: usize, col: usize) -> ([u8; 3], u8) {
        if self.internal {
            return (self.palette[row * self.tw + col], 255);
        }
        let at = row * self.stride + ((col * self.bits) >> 3);
        let s = &self.data[at..];
        match self.bits {
            1 | 2 | 4 | 8 => {
                let v = (s[0] >> ((col * self.bits) & 7)) & (255 >> (8 - self.bits));
                match self.format {
                    7 => ([0; 3], v * 17),
                    8..=10 => ([0; 3], v),
                    _ => (self.palette[v as usize], 255),
                }
            }
            16 => {
                let v = u16::from_be_bytes([s[0], s[1]]);
                match self.format {
                    12 => (
                        [
                            ((v >> 8) & 15) as u8 * 17,
                            ((v >> 4) & 15) as u8 * 17,
                            (v & 15) as u8 * 17,
                        ],
                        (v >> 12) as u8 * 17,
                    ),
                    11 => (
                        [five(v >> 10), five(v >> 5), five(v)],
                        if v & 0x8000 != 0 { 255 } else { 0 },
                    ),
                    _ => ([five(v >> 11), six(v >> 5), five(v)], 255),
                }
            }
            24 => ([s[0], s[1], s[2]], 255),
            _ => ([s[1], s[2], s[3]], s[0]),
        }
    }
}
pub fn render(bus: &impl Scanout) -> Option<Framebuffer> {
    let mode = bus.register(0x1d0);
    if !matches!(mode & 0x4003, 0x4001 | 0x4003) {
        return None;
    }
    let dims = bus.register(0x1d8);
    let width = (dims as usize & 255) * 16;
    let height = (dims as usize >> 16) & 1023;
    if width == 0 || height == 0 {
        return None;
    }
    let bg = rgb(bus.register(0x1d4));
    if mode & 3 == 3 {
        // PXD10RM §12.4.3. COLBAR overrides layer lookup. Hardware
        // patterns have zero layers so they cannot pass the optional
        // populated-layer test in the host.
        let mut rgba = vec![255; width * height * 4];
        let colors: [_; 8] = std::array::from_fn(|i| rgb(bus.register(0x1f4 + i as u32 * 4)));
        for (n, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel[..3].copy_from_slice(&colors[(n % width) / (width / 8)]);
        }
        let non_background = colors.iter().filter(|&&c| c != bg).count() * (width / 8) * height;
        return Some(Framebuffer {
            width,
            height,
            rgba,
            non_background,
            ..Default::default()
        });
    }
    let invalid = bus.invalid_layers();
    let mut layers = Vec::new();
    let mut skipped = 0;
    for i in 0..16 {
        let control = bus.register(i * 28 + 12);
        if control & 0x80000000 == 0 {
            continue;
        }
        if invalid & (1 << i) == 0
            && let Some(l) = Layer::read(bus, i, control, width, height)
        {
            layers.push(l)
        } else {
            skipped += 1
        }
    }
    let mut rgba = vec![255; width * height * 4];
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[..3].copy_from_slice(&bg)
    }
    let planes = match (mode >> 20) & 7 {
        n @ 2..=4 => n as u8,
        _ => 2,
    };
    let mut depth = vec![0u8; width * height];
    for l in &layers {
        for y in l.y0..l.y1 {
            for v in &mut depth[y * width + l.x0..y * width + l.x1] {
                *v += 1
            }
        }
    }
    for l in layers.iter().rev() {
        for y in l.y0..l.y1 {
            let row = (y as i32 - l.y) as usize % l.th;
            for x in l.x0..l.x1 {
                let p = y * width + x;
                depth[p] -= 1;
                if depth[p] >= planes {
                    continue;
                }
                let (src, alpha) = l.sample(row, (x as i32 - l.x) as usize % l.tw);
                l.blend.pixel(
                    &mut rgba[4 * p..4 * p + 3],
                    src,
                    alpha,
                    depth[p] + 1 == planes,
                );
            }
        }
    }
    panel::cursor(bus, &mut rgba, width, height);
    let bg = panel::output(bus, mode, &mut rgba, bg);
    let non_background = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|v| v[..3] != bg)
        .count();
    Some(Framebuffer {
        width,
        height,
        rgba,
        layers: layers.len() as u8,
        skipped,
        non_background,
    })
}
