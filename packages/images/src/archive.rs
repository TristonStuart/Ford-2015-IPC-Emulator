//! In-memory reader for ordinary single-disk VBF ZIP packages.
//! PKWARE APPNOTE 4.3.7, 4.3.9, 4.3.12 and 4.3.16. File names are
//! byte labels only. No filesystem paths are built from archive metadata.
mod inflate;
use crate::{Slot, vbf};

/// [RESTRICTION INPUT-03] Bounds on the host importer only. Allow
/// up to three full-size VBF inputs plus ordinary archive overhead.
pub const MAX_ZIP_BYTES: usize = 64 * 1024 * 1024;
const MAX_EXPANDED: usize = 3 * vbf::MAX_BYTES;
const LOCAL: u32 = 0x04034b50;
const CENTRAL: u32 = 0x02014b50;
const END: u32 = 0x06054b50;
const DESCRIPTOR: u32 = 0x08074b50;
type Result<T> = std::result::Result<T, &'static str>;

fn u16_at(bytes: &[u8], at: usize) -> Result<u16> {
    let part = bytes.get(at..at + 2).ok_or("truncated ZIP field")?;
    Ok(u16::from_le_bytes([part[0], part[1]]))
}
fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    let part = bytes.get(at..at + 4).ok_or("truncated ZIP field")?;
    Ok(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}
struct Directory<'a> {
    entries: u16,
    records: &'a [u8],
    local: &'a [u8],
}
fn directory(zip: &[u8]) -> Result<Directory<'_>> {
    let end = zip.len().checked_sub(22).ok_or("missing ZIP directory")?;
    let first = end.saturating_sub(u16::MAX as usize);
    let at = (first..=end)
        .rev()
        .find(|&a| {
            zip[a..].starts_with(&END.to_le_bytes())
                && u16_at(zip, a + 20).is_ok_and(|n| usize::from(n) == end - a)
        })
        .ok_or("missing ZIP directory")?;
    let record = &zip[at..];
    let entries = u16_at(record, 10)?;
    if u32_at(record, 4)? != 0 || u16_at(record, 8)? != entries {
        return Err("multi-disk ZIP is unsupported");
    }
    let size = u32_at(record, 12)?;
    let start = u32_at(record, 16)?;
    if entries == u16::MAX || size == u32::MAX || start == u32::MAX {
        return Err("ZIP64 is unsupported");
    }
    if start.checked_add(size) != Some(at as u32) {
        return Err("ZIP directory size or offset mismatch");
    }
    Ok(Directory {
        entries,
        records: &zip[start as usize..at],
        local: &zip[..start as usize],
    })
}
struct Entry<'a> {
    name: &'a [u8],
    flags: u16,
    method: u16,
    crc: u32,
    size: usize,
    compressed: usize,
    offset: usize,
}
impl<'a> Entry<'a> {
    fn next(records: &mut &'a [u8]) -> Result<Self> {
        let r = *records;
        if u32_at(r, 0)? != CENTRAL {
            return Err("invalid ZIP central header");
        }
        let end = 46 + usize::from(u16_at(r, 28)?);
        let total = end + usize::from(u16_at(r, 30)?) + usize::from(u16_at(r, 32)?);
        *records = r.get(total..).ok_or("truncated ZIP directory")?;
        if u16_at(r, 34)? != 0 {
            return Err("multi-disk ZIP is unsupported");
        }
        let (compressed, size, offset) = (u32_at(r, 20)?, u32_at(r, 24)?, u32_at(r, 42)?);
        if [compressed, size, offset].contains(&u32::MAX) {
            return Err("ZIP64 is unsupported");
        }
        Ok(Self {
            name: &r[46..end],
            flags: u16_at(r, 8)?,
            method: u16_at(r, 10)?,
            crc: u32_at(r, 16)?,
            size: size as usize,
            compressed: compressed as usize,
            offset: offset as usize,
        })
    }
    fn is_vbf(&self) -> bool {
        let name = self
            .name
            .rsplit(|&b| b == b'/' || b == b'\\')
            .next()
            .unwrap_or_default();
        // [RESTRICTION INPUT-03] Skip macOS metadata sidecars.
        !name.starts_with(b"._")
            && name.len() > 4
            && name[name.len() - 4..].eq_ignore_ascii_case(b".vbf")
    }
    fn lengths_match(&self, values: &[u8]) -> bool {
        u32_at(values, 0) == Ok(self.crc)
            && u32_at(values, 4) == Ok(self.compressed as u32)
            && u32_at(values, 8) == Ok(self.size as u32)
    }
    fn unpack(&self, local: &[u8]) -> Result<Vec<u8>> {
        let r = local
            .get(self.offset..)
            .ok_or("invalid ZIP member offset")?;
        if u32_at(r, 0)? != LOCAL || self.flags != u16_at(r, 6)? || self.method != u16_at(r, 8)? {
            return Err("ZIP local and central headers disagree");
        }
        if self.flags & 1 != 0 {
            return Err("encrypted ZIP member is unsupported");
        }
        if self.flags & !0x080e != 0 {
            return Err("unsupported ZIP member flags");
        }
        let end = 30 + usize::from(u16_at(r, 26)?);
        if r.get(30..end) != Some(self.name) {
            return Err("ZIP member names disagree");
        }
        let start = end + usize::from(u16_at(r, 28)?);
        let data = r
            .get(start..)
            .and_then(|b| b.get(..self.compressed))
            .ok_or("truncated ZIP member data")?;
        if self.flags & 8 == 0 {
            if !self.lengths_match(&r[14..]) {
                return Err("ZIP member checksums or lengths disagree");
            }
        } else {
            // A streaming writer may include the optional signature.
            // Check both forms in case the actual CRC equals that tag.
            let desc = &r[start + data.len()..];
            if !(self.lengths_match(desc)
                || desc
                    .strip_prefix(&DESCRIPTOR.to_le_bytes())
                    .is_some_and(|v| self.lengths_match(v)))
            {
                return Err("ZIP data descriptor mismatch");
            }
        }
        let bytes = match self.method {
            0 if data.len() == self.size => data.to_vec(),
            0 => return Err("stored ZIP member length mismatch"),
            8 => inflate::decode(data, self.size)?,
            _ => return Err("unsupported ZIP method, expected stored or deflate"),
        };
        if vbf::crc32(&bytes) != self.crc {
            return Err("ZIP member CRC32 mismatch");
        }
        Ok(bytes)
    }
}

/// Return the normalized image for the requested role. The caller
/// still chooses each slot. Other roles never populate it implicitly.
pub fn decode_vbf_zip(zip: &[u8], slot: Slot) -> Result<Vec<u8>> {
    if zip.len() > MAX_ZIP_BYTES {
        return Err("firmware ZIP larger than 64 MiB");
    }
    if !matches!(slot, Slot::Pbl | Slot::Application | Slot::Graphics) {
        return Err("ZIP input is for PBL, EXE or graphics VBF files only");
    }
    let mut d = directory(zip)?;
    let mut remaining = MAX_EXPANDED;
    let mut selected = None;
    for _ in 0..d.entries {
        let entry = Entry::next(&mut d.records)?;
        if !entry.is_vbf() {
            continue;
        }
        if entry.size > vbf::MAX_BYTES {
            return Err("VBF member larger than 20 MiB");
        }
        remaining = remaining
            .checked_sub(entry.size)
            .ok_or("ZIP VBF members exceed 60 MiB total")?;
        let bytes = entry.unpack(d.local)?;
        if vbf::declared_slot(&bytes)? != Some(slot) {
            continue;
        }
        if selected.is_some() {
            return Err("multiple VBF members for this slot, choose a single VBF file");
        }
        selected = Some(bytes);
    }
    if !d.records.is_empty() {
        return Err("ZIP directory count mismatch");
    }
    vbf::decode_vbf(
        &selected.ok_or("ZIP contains no VBF for the requested slot")?,
        slot,
    )
}

#[cfg(test)]
mod tests;
