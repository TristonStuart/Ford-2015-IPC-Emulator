//! Tracked fixtures are generated entirely from synthetic byte sequences.
use super::*;

fn pbl() -> Vec<u8> {
    let body = vec![0xaa; crate::PBL_SIZE];
    let mut records = Vec::from(0u32.to_be_bytes());
    records.extend((body.len() as u32).to_be_bytes());
    records.extend(&body);
    records.extend(vbf::crc16(&body).to_be_bytes());
    let mut header=format!("vbf_version=2.2; header {{sw_part_type=PBL;ecu_address=0x720;data_format_identifier=0;file_checksum=0x{:08x};}}",vbf::crc32(&records)).into_bytes();
    header.extend(records);
    header
}
fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes())
}
fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes())
}

#[derive(Clone, Copy)]
enum Mode {
    Stored,
    Deflate,
    Descriptor(bool),
}
fn fixture(members: &[(&str, &[u8])], mode: Mode) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, bytes) in members {
        let start = out.len();
        let mut local = [0u8; 30];
        let mut entry = [0u8; 46];
        let mut fields = [0u8; 12];
        let mut compressed = Vec::new();
        let deflate = !matches!(mode, Mode::Stored);
        if deflate {
            // One stored block in a raw DEFLATE member.
            let n = u16::try_from(bytes.len()).unwrap();
            compressed.push(1);
            compressed.extend(n.to_le_bytes());
            compressed.extend((!n).to_le_bytes())
        }
        compressed.extend(*bytes);
        put32(&mut fields, 0, vbf::crc32(bytes));
        put32(&mut fields, 4, compressed.len() as u32);
        put32(&mut fields, 8, bytes.len() as u32);
        put32(&mut local, 0, LOCAL);
        put16(&mut local, 4, 20);
        put16(
            &mut local,
            6,
            if matches!(mode, Mode::Descriptor(_)) {
                0x808
            } else {
                0
            },
        );
        put16(&mut local, 8, if deflate { 8 } else { 0 });
        if !matches!(mode, Mode::Descriptor(_)) {
            local[14..26].copy_from_slice(&fields)
        }
        put16(&mut local, 26, name.len() as u16);
        put32(&mut entry, 0, CENTRAL);
        entry[6..16].copy_from_slice(&local[4..14]);
        entry[16..28].copy_from_slice(&fields);
        put16(&mut entry, 28, name.len() as u16);
        put32(&mut entry, 42, start as u32);
        central.extend(entry);
        central.extend(name.as_bytes());
        out.extend(local);
        out.extend(name.as_bytes());
        out.extend(compressed);
        if let Mode::Descriptor(signed) = mode {
            if signed {
                out.extend(DESCRIPTOR.to_le_bytes())
            }
            out.extend(fields);
        }
    }
    let mut end = [0u8; 22];
    put32(&mut end, 0, END);
    put16(&mut end, 8, members.len() as u16);
    put16(&mut end, 10, members.len() as u16);
    put32(&mut end, 12, central.len() as u32);
    put32(&mut end, 16, out.len() as u32);
    put16(&mut end, 20, 3);
    out.extend(central);
    out.extend(end);
    out.extend(b"abc");
    out
}
#[test]
fn content_selects_role_with_or_without_streaming_descriptor() {
    let image = pbl();
    let other = b"vbf_version=2.2; header {sw_part_type=EXE;}";
    for mode in [
        Mode::Stored,
        Mode::Deflate,
        Mode::Descriptor(false),
        Mode::Descriptor(true),
    ] {
        let archive = fixture(
            &[
                ("notes", b"ignore"),
                ("__MACOSX/._x.vbf", b"metadata"),
                ("folder/PBL.VBF", other),
                ("folder/other.VbF", &image),
            ],
            mode,
        );
        let normalized = decode_vbf_zip(&archive, Slot::Pbl).unwrap();
        assert_eq!(normalized, vec![0xaa; crate::PBL_SIZE]);
        assert!(decode_vbf_zip(&archive, Slot::Graphics).is_err());
        assert!(decode_vbf_zip(&archive, Slot::DataFlash).is_err());
    }
}
#[test]
fn duplicate_images_and_bad_record_integrity_fail_distinctly() {
    let mut image = pbl();
    let a = fixture(&[("one.vbf", &image), ("two.vbf", &image)], Mode::Stored);
    assert!(
        decode_vbf_zip(&a, Slot::Pbl)
            .unwrap_err()
            .contains("multiple")
    );
    let mut damaged = fixture(&[("a.vbf", &image)], Mode::Stored);
    damaged[300] ^= 1;
    assert_eq!(
        decode_vbf_zip(&damaged, Slot::Pbl),
        Err("ZIP member CRC32 mismatch")
    );
    *image.last_mut().unwrap() ^= 1;
    let a = fixture(&[("a.vbf", &image)], Mode::Stored);
    assert_eq!(
        decode_vbf_zip(&a, Slot::Pbl),
        Err("VBF file CRC32 mismatch")
    );
}
#[test]
fn ordinary_archive_limits_and_consistency_are_enforced() {
    let a = fixture(&[("image.vbf", &pbl())], Mode::Descriptor(true));
    let end = a.len() - 25;
    let central = u32_at(&a, end + 16).unwrap() as usize;
    for index in [
        0,
        6,
        8,
        30,
        central - 1,
        central,
        central + 20,
        central + 42,
        end + 4,
        end + 8,
        end + 16,
        end + 20,
    ] {
        let mut bad = a.clone();
        bad[index] ^= 1;
        assert!(decode_vbf_zip(&bad, Slot::Pbl).is_err(), "{index}");
    }
    let mut encrypted = a.clone();
    encrypted[6] |= 1;
    encrypted[central + 8] |= 1;
    assert_eq!(
        decode_vbf_zip(&encrypted, Slot::Pbl),
        Err("encrypted ZIP member is unsupported")
    );
    let mut oversized = a.clone();
    put32(&mut oversized, central + 24, vbf::MAX_BYTES as u32 + 1);
    assert_eq!(
        decode_vbf_zip(&oversized, Slot::Pbl),
        Err("VBF member larger than 20 MiB")
    );
    for n in 1..=25 {
        assert!(decode_vbf_zip(&a[..a.len() - n], Slot::Pbl).is_err())
    }
}
