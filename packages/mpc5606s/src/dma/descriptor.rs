//! One active minor loop. Addresses are updated after a complete operand,
//! with optional modulo addressing. No whole-transfer buffer or host copy.
use super::{Beat, CSR_ACTIVE, CSR_START, descriptor};
use crate::registers::{DMA, Registers};
use e200::Width;

#[derive(Clone)]
struct Endpoint {
    address: u32,
    stride: i32,
    size: u32,
    modulo: u32,
    offset: i32,
}
impl Endpoint {
    fn next(&mut self, delta: i32) {
        let next = self.address.wrapping_add_signed(delta);
        self.address = (self.address & !self.modulo) | (next & self.modulo)
    }
    fn lane(&self, count: u32) -> (u32, Width) {
        (
            self.address.wrapping_add(count % self.size),
            match self.size {
                1 => Width::Byte,
                2 => Width::Half,
                _ => Width::Word,
            },
        )
    }
    fn progress(&mut self, n: u32) {
        if n.is_multiple_of(self.size) {
            self.next(self.stride);
        }
    }
}
#[derive(Clone)]
pub(super) struct Job {
    pub channel: u8,
    src: Endpoint,
    dst: Endpoint,
    bytes: u32,
    read: u32,
    written: u32,
    group: u32,
    stage: [u8; 32],
    pub csr: u32,
    pub citer: u32,
    pub biter: u32,
}
pub(super) fn iterations(n: u32) -> u32 {
    n & if n & 0x8000 != 0 { 511 } else { 0x7fff }
}
impl Job {
    pub fn load(r: &Registers, ch: u8) -> Result<Self, u32> {
        let p = descriptor(ch);
        let attr = r.half(p + 4);
        let minor = r.word(p + 8);
        let mapped = r.word(DMA) & 0x80 != 0;
        let adjust = mapped && minor & 0xc0000000 != 0;
        let bytes = if adjust {
            minor & 1023
        } else if mapped {
            minor & 0x3fffffff
        } else {
            minor
        };
        let offset = ((minor << 2) as i32) >> 12;
        let end = |n: u32, a: u32, stride: u32, offset_mask: u32| {
            let m = (attr >> n) & 31;
            Endpoint {
                address: r.word(p + a),
                stride: r.half(p + stride) as i16 as i32,
                size: 1 << ((attr >> (n - 3)) & 7),
                modulo: if m == 0 { u32::MAX } else { (1u32 << m) - 1 },
                offset: if adjust && minor & offset_mask != 0 {
                    offset
                } else {
                    0
                },
            }
        };
        let src = end(11, 0, 6, 1 << 31);
        let dst = end(3, 16, 22, 1 << 30);
        let group = src.size.max(dst.size);
        let citer = r.half(p + 20);
        let biter = r.half(p + 28);
        let csr = r.half(p + 30);
        let mut error = 0;
        for (e, bit) in [(&src, 7), (&dst, 5)] {
            if e.size > 32 || !e.address.is_multiple_of(e.size) {
                error |= 1 << bit;
            }
            if !(e.stride as u32).is_multiple_of(e.size) {
                error |= 1 << (bit - 1);
            }
        }
        if bytes == 0
            || !bytes.is_multiple_of(group)
            || iterations(citer) == 0
            || iterations(biter) == 0
            || (citer & 0x8000 != 0 && (citer >> 9) & 63 >= 16)
            || (csr & 32 != 0 && (csr >> 8) & 63 >= 16)
        {
            error |= super::COUNT_ERROR;
        }
        if error != 0 {
            return Err(error);
        }
        Ok(Self {
            channel: ch,
            src,
            dst,
            bytes,
            group,
            read: 0,
            written: 0,
            stage: [0; 32],
            csr: (csr | CSR_ACTIVE) & !CSR_START,
            citer,
            biter,
        })
    }
    pub fn can_preempt(&self) -> bool {
        self.read > 0 && self.read < self.bytes && self.between_groups()
    }
    pub fn between_groups(&self) -> bool {
        self.read == self.written && self.written.is_multiple_of(self.group)
    }
    pub fn beat(&self) -> Option<Beat> {
        if self.written == self.bytes {
            return None;
        }
        if self.read == self.written || !self.read.is_multiple_of(self.group) {
            let (address, width) = self.src.lane(self.read);
            Some(Beat::Read { address, width })
        } else {
            let (address, width) = self.dst.lane(self.written);
            let i = (self.written % self.group) as usize;
            let mut data = [0; 4];
            let size = width as usize;
            data[4 - size..].copy_from_slice(&self.stage[i..i + size]);
            Some(Beat::Write {
                address,
                width,
                value: u32::from_be_bytes(data),
            })
        }
    }
    pub fn complete(&mut self, beat: Beat, data: u32) {
        match beat {
            Beat::Read { width, .. } => {
                let i = (self.read % self.group) as usize;
                let size = width as usize;
                self.stage[i..i + size].copy_from_slice(&data.to_be_bytes()[4 - size..]);
                self.read += size as u32;
                self.src.progress(self.read);
            }
            Beat::Write { width, .. } => {
                self.written += width as u32;
                self.dst.progress(self.written);
            }
        }
    }
    pub fn update(&mut self, r: &mut Registers, last: bool, gather: bool) {
        let p = descriptor(self.channel);
        let source = if last {
            r.word(p + 12) as i32
        } else {
            self.src.offset
        };
        // DLAST_SGA is a descriptor pointer during a reload.
        let dest = if gather {
            0
        } else if last {
            r.word(p + 24) as i32
        } else {
            self.dst.offset
        };
        self.src.next(source);
        self.dst.next(dest);
        r.put(p, self.src.address);
        r.put(p + 16, self.dst.address);
        r.set(
            p + 20,
            Width::Half,
            if last { self.biter } else { self.citer - 1 },
        );
    }
}
