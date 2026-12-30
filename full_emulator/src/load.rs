//! Local file handling stays out of the portable image decoders.
use images::{
    Encoding, ImageSet, MAX_BYTES, MAX_ZIP_BYTES, Slot, as_built, decode_vbf, decode_vbf_zip,
};
use std::{fs::File, io::Read, path::Path};

pub fn label(slot: Slot) -> &'static str {
    match slot {
        Slot::Pbl => "PBL",
        Slot::Application => "EXE",
        Slot::Graphics => "DATA",
        Slot::Eeprom(_) => "EEPROM",
        Slot::DataFlash => "DFlash",
        Slot::BootRom => "ROM",
    }
}

pub fn insert(
    set: &mut ImageSet,
    slot: Slot,
    path: &Path,
    configuration: bool,
) -> Result<&'static str, String> {
    let label = label(slot);
    let file = File::open(path).map_err(|e| format!("Cannot open {label}. {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let archive = ext.eq_ignore_ascii_case("zip");
    if archive && !matches!(slot, Slot::Pbl | Slot::Application | Slot::Graphics) {
        return Err("ZIP input is for PBL, EXE or graphics VBF files only".into());
    }
    let vbf = ext.eq_ignore_ascii_case("vbf");
    let limit = if archive {
        MAX_ZIP_BYTES
    } else if configuration {
        2_000_000
    } else if vbf {
        MAX_BYTES
    } else {
        slot.capacity()
    };
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(format!(
            "Expected a regular file of at most {limit} bytes for {label}"
        ));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if configuration {
        let chip =
            as_built(std::str::from_utf8(&bytes).map_err(|_| "expected UTF-8 .ab or .abt")?)?;
        eprintln!("Model  [INPUT-02] Using six As-Built blocks. Remaining EEPROM erased.");
        set.put(Slot::Eeprom(Encoding::Physical), &chip)
    } else if vbf || archive {
        let decoder = if archive { decode_vbf_zip } else { decode_vbf };
        let region = decoder(&bytes, slot).map_err(|e| format!("{label} — {e}"))?;
        let kind = if archive { "ZIP/VBF" } else { "VBF" };
        eprintln!("{kind}    {slot:?} file and decoded record checksums match");
        set.put(slot, &region)
    } else {
        if slot == Slot::Eeprom(Encoding::Logical) {
            eprintln!("Import Logical EEPROM converted to physical polarity once")
        }
        set.put(slot, &bytes)
    }
    .map_err(|e| e.to_string())?;
    Ok(if archive {
        "ZIP/VBF"
    } else if vbf {
        "VBF"
    } else if configuration {
        "As-Built"
    } else if let Slot::Eeprom(format) = slot {
        match format {
            Encoding::Logical => "Logical",
            Encoding::Physical => "Physical",
        }
    } else {
        "Raw"
    })
}

/// Offline CAN input only. The parser retains timestamps and actual
/// external frames. Guest outcomes come from the new execution.
pub fn recording(
    path: &Path,
    route: Option<ipc_core::Channel>,
) -> Result<ipc_core::Recording, String> {
    if !path
        .metadata()
        .map_err(|e| format!("CAN input: {e}"))?
        .is_file()
    {
        return Err("CAN input must be a regular recording file".into());
    }
    let file = File::open(path).map_err(|e| format!("CAN input: {e}"))?;
    let mut recording =
        ipc_core::Recording::parse(std::io::BufReader::new(file), ipc_core::REFERENCE_HZ)
            .map_err(|e| e.to_string())?;
    if let Some(target) = route {
        recording.route(target)?
    }
    Ok(recording)
}
