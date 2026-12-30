//! [MODEL INPUT-02] Turn twelve validated FR33 IPC rows into a sparse
//! physical EEPROM. No other module, service history or vehicle ID is added.
use crate::CHIP_SIZE;
const LIMIT: usize = 2_000_000;
fn add(
    rows: &mut [Option<Vec<u8>>; 12],
    block: usize,
    line: usize,
    hex: &str,
) -> Result<(), &'static str> {
    if !(1..=6).contains(&block) || !(1..=2).contains(&line) {
        return Err("unexpected IPC row");
    }
    let slot = &mut rows[(block - 1) * 2 + line - 1];
    if slot.is_some() {
        return Err("duplicate IPC row");
    }
    if !hex.is_ascii() || hex.len() != if line == 1 { 12 } else { 8 } {
        return Err("wrong row size");
    }
    let mut bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| "invalid IPC encoding")?;
    let check = bytes.pop().unwrap();
    let sum = bytes
        .iter()
        .fold((39 + block + line) as u8, |s, v| s.wrapping_add(*v));
    if check != sum {
        return Err("IPC row checksum mismatch");
    }
    *slot = Some(bytes);
    Ok(())
}
fn digits(s: &str) -> Result<usize, &'static str> {
    s.parse().map_err(|_| "invalid IPC label")
}
/// Accept compact IPC ABT exports and the observed AS_BUILT_DATA XML subset.
/// XML references and declarations of external entities are never expanded.
pub fn as_built(input: &str) -> Result<[u8; CHIP_SIZE], &'static str> {
    if input.len() > LIMIT {
        return Err("As-Built file too large");
    }
    let mut rows = std::array::from_fn(|_| None);
    let text = input.trim_start_matches('\u{feff}').trim();
    if text.starts_with('<') {
        if text.contains("<!")
            || !text.contains("<AS_BUILT_DATA>")
            || !text.ends_with("</AS_BUILT_DATA>")
        {
            return Err("unsupported XML form");
        }
        for record in text.split("<DATA ").skip(1) {
            let (tag, content) = record.split_once('>').ok_or("incomplete DATA tag")?;
            let Some(label) = tag.strip_prefix("LABEL=\"720-") else {
                continue;
            };
            let (block, row) = label
                .strip_suffix('"')
                .and_then(|v| v.split_once('-'))
                .ok_or("invalid IPC label")?;
            let mut rest = content
                .split_once("</DATA>")
                .ok_or("incomplete IPC record")?
                .0
                .trim();
            let mut hex = String::new();
            while !rest.is_empty() {
                if let Some(empty) = rest
                    .strip_prefix("<CODE />")
                    .or_else(|| rest.strip_prefix("<CODE/>"))
                {
                    rest = empty.trim_start();
                    continue;
                }
                let (value, next) = rest
                    .strip_prefix("<CODE>")
                    .and_then(|s| s.split_once("</CODE>"))
                    .ok_or("invalid CODE field")?;
                hex.push_str(value.trim());
                rest = next.trim_start();
            }
            add(&mut rows, digits(block)?, digits(row)?, &hex)?;
        }
    } else {
        for row in text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with(';'))
        {
            let s = row
                .strip_prefix("720G")
                .ok_or("expected compact 720G rows")?;
            let (block, rest) = s.split_once('G').ok_or("invalid IPC label")?;
            let (line, hex) = rest.split_at_checked(1).ok_or("missing line")?;
            add(&mut rows, digits(block)?, digits(line)?, hex)?;
        }
    }
    let mut payload = Vec::new();
    for row in rows {
        payload.extend(row.ok_or("expected all twelve IPC configuration rows")?)
    }
    let mut chip = [0xff; CHIP_SIZE];
    for (i, pair) in payload.as_chunks::<2>().0.iter().enumerate() {
        let word = (!u16::from_le_bytes([pair[0], pair[1]])).to_be_bytes();
        let start = 2 * (0x180 + 3 * i);
        for copy in chip[start..start + 6].as_chunks_mut::<2>().0 {
            *copy = word
        }
    }
    Ok(chip)
}
