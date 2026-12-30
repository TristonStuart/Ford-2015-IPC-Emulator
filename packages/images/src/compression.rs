//! Ford DFI 0x10. Each block starts with a fresh 1,024-byte dictionary.
struct Bits<'a> {
    data: &'a [u8],
    cursor: usize,
    available: u32,
    buffer: u32,
}
impl Bits<'_> {
    fn next(&mut self, n: u32) -> Result<u32, &'static str> {
        while self.available < n {
            self.buffer = (self.buffer << 8)
                | u32::from(*self.data.get(self.cursor).ok_or("truncated LZSS record")?);
            self.cursor += 1;
            self.available += 8;
        }
        self.available -= n;
        Ok((self.buffer >> self.available) & ((1 << n) - 1))
    }
}

pub(super) fn expand(data: &[u8], limit: usize) -> Result<Vec<u8>, &'static str> {
    let mut stream = Bits {
        data,
        cursor: 0,
        available: 0,
        buffer: 0,
    };
    let mut window = [0u8; 1024];
    let mut output = Vec::new();
    loop {
        if stream.next(1)? != 0 {
            if output.len() >= limit {
                return Err("expanded VBF exceeds slot");
            }
            let v = stream.next(8)? as u8;
            output.push(v);
            window[output.len() & 1023] = v;
        } else {
            let offset = stream.next(10)? as usize;
            if offset == 0 {
                break;
            }
            let n = stream.next(4)? as usize + 2;
            if output.len() + n > limit {
                return Err("expanded VBF exceeds slot");
            }
            // References may overlap freshly produced output.
            for j in 0..n {
                let v = window[(offset + j) & 1023];
                output.push(v);
                window[output.len() & 1023] = v;
            }
        }
    }
    if stream.cursor != data.len() || stream.buffer & ((1 << stream.available) - 1) != 0 {
        return Err("invalid compressed record trailer");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_copy_and_limits() {
        let v = [0xa0, 0x80, 0x12, 0, 0];
        assert_eq!(expand(&v, 5).unwrap(), b"AAAAA");
        assert!(expand(&v, 4).is_err());
        assert!(expand(&v[..3], 5).is_err());
    }
}
