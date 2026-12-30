//! Raw DEFLATE for a bounded ZIP member (RFC 1951 sections 3.1–3.2).
//! The archive reader checks the exact output length and CRC after
//! expansion. No path or stream outside this slice is accessed.
type Result<T> = std::result::Result<T, &'static str>;

struct Bits<'a> {
    input: &'a [u8],
    pending: u32,
    count: u8,
}
impl Bits<'_> {
    fn take(&mut self, width: u8) -> Result<usize> {
        while self.count < width {
            let (byte, rest) = self
                .input
                .split_first()
                .ok_or("truncated ZIP deflate stream")?;
            self.input = rest;
            self.pending |= u32::from(*byte) << self.count;
            self.count += 8;
        }
        let value = self.pending & ((1 << width) - 1);
        self.pending >>= width;
        self.count -= width;
        Ok(value as usize)
    }
    fn stored(&mut self, out: &mut Vec<u8>, limit: usize) -> Result<()> {
        // A stored block begins on the next byte boundary.
        self.pending = 0;
        self.count = 0;
        let n = self.take(16)?;
        if self.take(16)? != n ^ 0xffff {
            return Err("invalid stored deflate length");
        }
        if n > limit - out.len() {
            return Err("ZIP member exceeds its declared size");
        }
        let (bytes, rest) = self
            .input
            .split_at_checked(n)
            .ok_or("truncated stored deflate block")?;
        out.extend_from_slice(bytes);
        self.input = rest;
        Ok(())
    }
}

/// Canonical codes, ordered by bit length, then by symbol number.
/// No table indexed by arbitrary bitstrings or allocations per symbol.
struct Alphabet {
    counts: [u16; 16],
    symbols: Vec<u16>,
    longest: usize,
}
impl Alphabet {
    fn build(lengths: &[u8], single: bool) -> Result<Self> {
        let mut counts = [0u16; 16];
        for &n in lengths {
            if n != 0 {
                counts[n as usize] += 1
            }
        }
        let mut unused = 1i32;
        let mut longest = 0;
        for (n, &count) in counts.iter().enumerate().skip(1) {
            unused = unused * 2 - i32::from(count);
            if unused < 0 {
                return Err("oversubscribed deflate code tree");
            }
            if count != 0 {
                longest = n
            }
        }
        // One distance or literal symbol can use just one bit. An
        // empty distance alphabet is valid until a match requires it.
        if unused != 0 && !(single && longest <= 1) {
            return Err("incomplete deflate code tree");
        }
        let mut symbols = Vec::with_capacity(lengths.len());
        for n in 1..=longest {
            for (value, &length) in lengths.iter().enumerate() {
                if length as usize == n {
                    symbols.push(value as u16)
                }
            }
        }
        Ok(Self {
            counts,
            symbols,
            longest,
        })
    }
    fn read(&self, stream: &mut Bits<'_>) -> Result<usize> {
        let mut first = 0usize;
        let mut index = 0;
        let mut code = 0;
        for width in 1..=self.longest {
            // Prefix codes arrive most-significant bit first, unlike
            // the additional numeric fields read with Bits::take.
            code = (code << 1) | stream.take(1)?;
            let count = usize::from(self.counts[width]);
            if code < first + count {
                return Ok(usize::from(self.symbols[index + code - first]));
            }
            index += count;
            first = (first + count) << 1;
        }
        Err("unknown deflate symbol")
    }
}

struct Tables {
    literals: Alphabet,
    distances: Alphabet,
}
impl Tables {
    fn fixed() -> Result<Self> {
        let mut lengths = [8; 288];
        lengths[144..256].fill(9);
        lengths[256..280].fill(7);
        Ok(Self {
            literals: Alphabet::build(&lengths, false)?,
            distances: Alphabet::build(&[5; 32], false)?,
        })
    }
    fn dynamic(bits: &mut Bits<'_>) -> Result<Self> {
        const ORDER: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let literals = bits.take(5)? + 257;
        let distances = bits.take(5)? + 1;
        let n = bits.take(4)? + 4;
        if literals > 286 {
            return Err("invalid deflate literal count");
        }
        let mut codes = [0; 19];
        for &slot in &ORDER[..n] {
            codes[slot] = bits.take(3)? as u8
        }
        let table = Alphabet::build(&codes, false)?;
        let total = literals + distances;
        let mut lengths = Vec::with_capacity(total);
        while lengths.len() < total {
            let (n, length) = match table.read(bits)? {
                v @ 0..=15 => (1, v as u8),
                16 => (
                    bits.take(2)? + 3,
                    *lengths.last().ok_or("deflate repeat has no prior length")?,
                ),
                17 => (bits.take(3)? + 3, 0),
                18 => (bits.take(7)? + 11, 0),
                _ => return Err("invalid deflate repeat code"),
            };
            if n > total - lengths.len() {
                return Err("deflate repeat exceeds alphabet");
            }
            lengths.resize(lengths.len() + n, length);
        }
        if lengths[256] == 0 {
            return Err("missing deflate end code");
        }
        Ok(Self {
            literals: Alphabet::build(&lengths[..literals], true)?,
            distances: Alphabet::build(&lengths[literals..], true)?,
        })
    }
    fn expand(&self, bits: &mut Bits<'_>, out: &mut Vec<u8>, limit: usize) -> Result<()> {
        const LENGTH: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        loop {
            match self.literals.read(bits)? {
                byte @ 0..=255 => {
                    if out.len() == limit {
                        return Err("ZIP member exceeds its declared size");
                    }
                    out.push(byte as u8)
                }
                256 => return Ok(()),
                symbol @ 257..=285 => {
                    let index = symbol - 257;
                    let extra = if index == 28 {
                        0
                    } else {
                        (index as u8 / 4).saturating_sub(1)
                    };
                    let n = LENGTH[index] + bits.take(extra)?;
                    let code = self.distances.read(bits)?;
                    let offset = match code {
                        0..=3 => code + 1,
                        4..=29 => {
                            let extra = code as u8 / 2 - 1;
                            1 + ((2 + (code & 1)) << extra) + bits.take(extra)?
                        }
                        _ => return Err("reserved deflate distance"),
                    };
                    if offset > out.len() {
                        return Err("invalid deflate back-reference");
                    }
                    if n > limit - out.len() {
                        return Err("ZIP member exceeds its declared size");
                    }
                    // Matches may overlap the bytes generated so far.
                    for _ in 0..n {
                        out.push(out[out.len() - offset])
                    }
                }
                _ => return Err("reserved deflate length"),
            }
        }
    }
}

pub(super) fn decode(input: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut bits = Bits {
        input,
        pending: 0,
        count: 0,
    };
    let mut out = Vec::with_capacity(size);
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => bits.stored(&mut out, size)?,
            1 => Tables::fixed()?.expand(&mut bits, &mut out, size)?,
            2 => Tables::dynamic(&mut bits)?.expand(&mut bits, &mut out, size)?,
            _ => return Err("reserved deflate block type"),
        }
        if last {
            break;
        }
    }
    if !bits.input.is_empty() || out.len() != size {
        return Err("ZIP deflate length mismatch");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_and_fixed_blocks_share_a_single_output() {
        let data = [
            0, 3, 0, 0xfc, 0xff, 1, 2, 3, 0x73, 0xce, 0xcf, 0x2b, 0x29, 0xca, 0xcf, 1, 0,
        ];
        assert_eq!(decode(&data, 10).unwrap(), b"\x01\x02\x03Control");
        assert!(decode(&data, 9).is_err());
        assert!(decode(&data, 11).is_err());
        assert!(decode(&[7], 1).is_err());
        assert!(decode(&[1, 0, 0, 0, 0], 0).is_err());
    }
    #[test]
    fn fixed_and_dynamic_streams_from_independent_zlib_encoder() {
        let fixed = &[
            0x4b, 0x4c, 0x4a, 0x4e, 0x49, 0x4d, 0x4b, 0xcf, 0x48, 0x1c, 0xa4, 0x34, 0,
        ];
        assert_eq!(decode(fixed, 160).unwrap(), b"abcdefgh".repeat(20));
        let dynamic = &[
            0xed, 0xc1, 1, 0x0d, 0, 0, 0, 0xc2, 0xa0, 0x9e, 0xef, 0x1f, 0xc4, 0x1e, 0x0e, 0x28, 0,
            0, 0, 0xe0, 0xdd, 0,
        ];
        assert_eq!(decode(dynamic, 4096).unwrap(), [b'Z'; 4096]);
        for n in 0..dynamic.len() {
            assert!(decode(&dynamic[..n], 4096).is_err())
        }
        let mut extra = dynamic.to_vec();
        extra.push(0);
        assert!(decode(&extra, 4096).is_err());
        assert!(decode(dynamic, 4095).is_err());
        assert!(Alphabet::build(&[1, 1, 1], false).is_err());
        assert!(Alphabet::build(&[1, 2], true).is_err())
    }
}
