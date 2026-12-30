//! Local FR33 firmware container importer. CRCs detect accidental damage.
//! These checks are separate from the decisions of guest boot firmware.
use crate::{Slot, compression::expand};

pub const MAX_BYTES: usize = 20 * 1024 * 1024;
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &v in data {
        crc ^= u32::from(v);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 }
        }
    }
    !crc
}
pub(super) fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &v in data {
        crc ^= u16::from(v) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 }
        }
    }
    crc
}

fn header(input: &[u8]) -> Result<(String, &[u8]), &'static str> {
    let mut text = String::new();
    let mut quoted = false;
    let mut comment = false;
    let mut escape = false;
    let mut depth = 0i32;
    for (i, &ch) in input.iter().take(65536).enumerate() {
        if comment && ch != b'\n' && ch != b'\r' {
            continue;
        }
        comment = false;
        if escape {
            escape = false;
            continue;
        }
        if ch == b'"' {
            quoted = !quoted;
            text.push(' ');
            continue;
        }
        if quoted {
            escape = ch == b'\\';
            continue;
        }
        if ch == b'/' && input.get(i + 1) == Some(&b'/') {
            comment = true;
            continue;
        }
        if !ch.is_ascii() {
            return Err("non-ASCII VBF header");
        }
        text.push(char::from(ch).to_ascii_lowercase());
        match ch {
            b'{' => depth += 1,
            b'}' if depth == 1 => return Ok((text, &input[i + 1..])),
            b'}' if depth > 1 => depth -= 1,
            b'}' => return Err("unexpected closing brace in VBF"),
            _ => {}
        }
    }
    Err("missing or oversized VBF header")
}
fn field<'a>(header: &'a str, key: &str) -> Result<&'a str, &'static str> {
    let mut values = header
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, _)| k.trim() == key);
    let v = values.next().ok_or("missing VBF field")?.1.trim();
    if values.next().is_some() {
        return Err("duplicate VBF field");
    }
    Ok(v)
}
fn number(s: &str) -> Result<u32, &'static str> {
    if let Some(raw) = s.strip_prefix("0x") {
        u32::from_str_radix(raw, 16)
    } else {
        s.parse()
    }
    .map_err(|_| "invalid VBF number")
}
fn be32(data: &[u8]) -> u32 {
    u32::from_be_bytes(data[..4].try_into().unwrap())
}

fn parsed(input: &[u8]) -> Result<(String, &[u8]), &'static str> {
    if input.len() > MAX_BYTES {
        return Err("VBF larger than 20 MiB");
    }
    let (text, tail) = header(input)?;
    let (prefix, _) = text.split_once('{').ok_or("missing VBF header")?;
    let (version, key) = prefix.split_once(';').ok_or("missing VBF version")?;
    let (label, n) = version.split_once('=').ok_or("invalid VBF version")?;
    if label.trim() != "vbf_version" || !n.trim().starts_with("2.") || key.trim() != "header" {
        return Err("expected VBF v2");
    }
    Ok((text, tail))
}
fn role(body: &str) -> Result<Option<Slot>, &'static str> {
    Ok(match field(body, "sw_part_type")? {
        "pbl" => Some(Slot::Pbl),
        "exe" => Some(Slot::Application),
        "data" => Some(Slot::Graphics),
        _ => None,
    })
}
/// Match an archive member by its declared content, never its name.
pub(super) fn declared_slot(input: &[u8]) -> Result<Option<Slot>, &'static str> {
    let (text, _) = parsed(input)?;
    let (_, body) = text.split_once('{').ok_or("missing VBF header")?;
    role(body)
}

/// [RESTRICTION INPUT-01] Exact, contiguous FR33 images. Bounded host
/// parsing is an import rule only. It says nothing about IPC acceptance.
pub fn decode_vbf(input: &[u8], slot: Slot) -> Result<Vec<u8>, &'static str> {
    let (text, mut tail) = parsed(input)?;
    let (_, body) = text.split_once('{').ok_or("missing VBF header")?;
    if role(body)? != Some(slot) {
        return Err("VBF type does not match requested slot");
    }
    let address = match slot {
        Slot::Pbl => 0u32,
        Slot::Application => 0x8000,
        Slot::Graphics => 0x80000000,
        _ => return Err("invalid VBF slot"),
    };
    if number(field(body, "ecu_address")?)? != 0x720 {
        return Err("unexpected VBF module");
    }
    let dfi = number(field(body, "data_format_identifier")?)?;
    if !matches!(dfi, 0 | 0x10) {
        return Err("unsupported VBF data format");
    }
    if number(field(body, "file_checksum")?)? != crc32(tail) {
        return Err("VBF file CRC32 mismatch");
    }
    let mut parts = Vec::new();
    let mut remaining = slot.capacity();
    while !tail.is_empty() {
        if parts.len() == 256 || tail.len() < 10 {
            return Err("invalid VBF record header");
        }
        let start = be32(tail);
        let len = be32(&tail[4..]) as usize;
        if len == 0 || len > tail.len() - 10 {
            return Err("truncated or empty VBF record");
        }
        let bytes = &tail[8..8 + len];
        let crc = u16::from_be_bytes([tail[8 + len], tail[9 + len]]);
        tail = &tail[10 + len..];
        let data = if dfi == 0x10 {
            expand(bytes, remaining)?
        } else {
            bytes.to_vec()
        };
        if data.is_empty() || data.len() > remaining {
            return Err("VBF decoded length exceeds region");
        }
        if crc16(&data) != crc {
            return Err("VBF record CRC16 mismatch");
        }
        remaining -= data.len();
        parts.push((start, data));
    }
    if remaining != 0 && !(slot == Slot::Graphics && remaining == 16) {
        return Err("incomplete VBF image");
    }
    parts.sort_by_key(|(a, _)| *a);
    let mut output = Vec::with_capacity(slot.capacity() - remaining);
    for (start, data) in parts {
        if start != address + output.len() as u32 {
            return Err("non-contiguous or overlapping VBF addresses");
        }
        output.extend_from_slice(&data)
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_checksums() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        assert_eq!(crc16(b"123456789"), 0x29b1)
    }
    #[test]
    fn contiguous_records_and_damage() {
        let mut records = Vec::new();
        for start in [16384u32, 0] {
            let block = vec![(start >> 8) as u8; 16384];
            records.extend(start.to_be_bytes());
            records.extend(16384u32.to_be_bytes());
            records.extend(&block);
            records.extend(crc16(&block).to_be_bytes());
        }
        let wrap = |payload: &[u8]| {
            let mut v=format!("vbf_version=2.4; header {{ // }}\n sw_part_number=\"label }}\";sw_part_type=PBL;ecu_address=0x720;erase={{{{0,32768}}}};data_format_identifier=0;file_checksum=0x{:08x};}}",crc32(payload)).into_bytes();
            v.extend(payload);
            v
        };
        let mut v = wrap(&records);
        let out = decode_vbf(&v, Slot::Pbl).unwrap();
        assert_eq!((out[0], out[16384]), (0, 64));
        assert!(decode_vbf(&v, Slot::Graphics).is_err());
        *v.last_mut().unwrap() ^= 1;
        assert_eq!(
            decode_vbf(&v, Slot::Pbl).unwrap_err(),
            "VBF file CRC32 mismatch"
        );
        records[2] = 0;
        assert!(decode_vbf(&wrap(&records), Slot::Pbl).is_err());
        records[9] ^= 1;
        assert_eq!(
            decode_vbf(&wrap(&records), Slot::Pbl).unwrap_err(),
            "VBF record CRC16 mismatch"
        )
    }
}
