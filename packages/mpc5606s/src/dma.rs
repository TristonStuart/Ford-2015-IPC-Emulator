//! Decode transfer descriptors here. The board owns physical memory copies.
use crate::registers::{Registers, TCD};
use e200::{Access, BusFault, FaultKind, Width};
#[derive(Debug, Clone, Copy)]
pub struct Transfer {
    pub channel: u8,
    pub source: u32,
    pub destination: u32,
    pub count: u32,
    pub source_width: u32,
    pub dest_width: u32,
    pub source_stride: i32,
    pub dest_stride: i32,
    pub repeat: u32,
    pub source_adjust: i32,
    pub dest_adjust: i32,
}
impl Transfer {
    pub(crate) fn start(r: &Registers, channel: u8) -> Result<Self, BusFault> {
        let a = TCD + u32::from(channel) * 32;
        let attr = r.half(a + 4);
        let mut count = r.word(a + 8);
        let src = 1 << ((attr >> 8) & 7);
        let dest = 1 << (attr & 7);
        let n = r.half(a + 20);
        let repeat = n & if n & 0x8000 != 0 { 511 } else { 0x7fff };
        let (mut source_adjust, mut dest_adjust) = (0, 0);
        if count & 0xc0000000 != 0 {
            let adjust = ((count << 2) as i32) >> 12;
            if count & 0x80000000 != 0 {
                source_adjust = adjust
            }
            if count & 0x40000000 != 0 {
                dest_adjust = adjust
            }
            count &= 1023;
        }
        // [RESTRICTION DMA-01] Bound host work for one synchronous copy.
        if repeat == 0
            || count == 0
            || u64::from(count) * u64::from(repeat) > 0x1000000
            || !count.is_multiple_of(src)
            || !count.is_multiple_of(dest)
        {
            return Err(BusFault {
                address: a,
                width: Width::Word,
                access: Access::Write,
                kind: FaultKind::UnsupportedDma,
            });
        }
        Ok(Self {
            channel,
            source: r.word(a),
            destination: r.word(a + 16),
            count,
            repeat,
            source_width: src,
            dest_width: dest,
            source_stride: r.half(a + 6) as i16 as i32,
            dest_stride: r.half(a + 22) as i16 as i32,
            source_adjust,
            dest_adjust,
        })
    }
}
