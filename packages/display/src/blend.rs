//! Pixel blending. PXD10RM §12.4.5.5–7, tables 12-62 and 12-63.
//! A higher-priority pixel can key, replace, modulate or mix with the
//! accumulated lower-priority color. No CPU or register-file dependency.
pub(crate) type Color = [u8; 3];
pub(crate) fn rgb(v: u32) -> Color {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn mix(dst: &mut [u8], src: Color, alpha: u8) {
    // [ASSUMPTION LCD-05] Endpoints bypass normalization. Interior
    // values use eqs. 12-56/57 (shift right eight and add one).
    match alpha {
        0 => (),
        255 => dst.copy_from_slice(&src),
        _ => {
            let a = u32::from(alpha);
            for (d, s) in dst.iter_mut().zip(src) {
                let sum = u32::from(s) * a + u32::from(*d) * (255 - a);
                *d = ((sum >> 8) + 1) as u8;
            }
        }
    }
}

pub(crate) struct Blend {
    pub mode: u32,
    pub hi: Color,
    pub lo: Color,
    pub ink: Color,
    pub paper: Color,
}

impl Blend {
    pub fn pixel(&self, dst: &mut [u8], mut src: Color, pixel_alpha: u8, base: bool) {
        let format = (self.mode >> 16) & 15;
        let level = (self.mode >> 20) as u8;
        let blend = self.mode & 3;
        let key = self.mode & 4 != 0;
        if matches!(format, 9 | 10) {
            // Signed luminance offset, in sixteens in four-bit mode.
            let offset = (if format == 9 {
                pixel_alpha << 4
            } else {
                pixel_alpha
            }) as i8;
            for d in dst {
                *d = d.saturating_add_signed(offset);
            }
            return;
        }
        let mask = matches!(format, 7 | 8);
        let foreground_only = mask && key && blend == 2;
        if mask {
            // Most transparency modes pre-blend the two descriptor
            // colors first. Case 6 ignores the paper color.
            src = self.ink;
            if !foreground_only {
                src = self.paper;
                mix(&mut src, self.ink, pixel_alpha);
            }
        }
        if base {
            dst.copy_from_slice(&src);
            return;
        }
        let selected = key && (0..3).all(|i| src[i] >= self.lo[i] && src[i] <= self.hi[i]);
        let argb = matches!(format, 6 | 11 | 12);
        let a = match blend {
            1 if !key || selected => {
                if argb {
                    pixel_alpha
                } else {
                    level
                }
            }
            1 => 255,
            _ if selected => 0,
            2 if argb || foreground_only => {
                ((u32::from(pixel_alpha) * u32::from(level) + 127) / 255) as u8
            }
            2 => level,
            _ => 255,
        };
        mix(dst, src, a)
    }
}
