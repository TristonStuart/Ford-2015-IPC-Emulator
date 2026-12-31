# Inputs and storage

See [Get firmware from Ford](first_run.md#get-firmware-from-ford) for the tested FR33 reference pair, IDs and download steps. Graphics DATA goes in `--data`. The optional `--dflash` slot accepts a different image.

Use local images you are authorized to use. Select raw files, supported Ford VBFs or their ZIP packages. Choose **Check inputs** in the Mac firmware profile to check the files before applying a change. The separate CLI flags identify the intended slots. An invalid file is an **import error**. A CPU fetch fault after boot is a separate outcome.

| Argument | Expected contents | Address or role |
| --- | --- | --- |
| `--pbl` | 32,768 bytes | Program flash at zero |
| `--exe` | 1,015,808 bytes | Program flash at 0x8000 |
| `--data` | 16,777,200 or 16,777,216 bytes | Display resource flash at 0x80000000 |
| `--dflash` | 65,536 raw bytes | [Internal data flash](data_flash.md) at 0x00800000. Save an independent copy with `--save-dflash`. |
| `--boot-rom` | Optional 8,192-byte MCU ROM or 16,384-byte window | Read-only from 0xFFFFC000 |
| `--eeprom-example gt` | [Built-in GT example](../example_assets/2015_mustang_gt/README.md) | 2,048 synthetic logical bytes, complemented once |
| `--eeprom-logical` | 2,048 bytes, 1,024 MSB-first words | Complement each byte once |
| `--eeprom-physical` | 2,048 bytes in chip polarity | Direct copy |
| `--as-built` | IPC .abt or compatible vehicle XML .ab | Build a sparse physical EEPROM |

Choose at most one of the four EEPROM sources. Omitting all four starts the chip erased. Duplicate slots fail. Physical program storage, external DATA and EEPROM are separate. Absent code, data and graphics flash start erased. The MCU boot window has separate semantics. The input report identifies absent slots and prints CRC32 of each normalized region. The CRC identifies accidental mismatches, not authenticity. Treat runs and exports as private.

## Check a set before boot

```sh
cargo run --release --locked --offline -- --check-inputs --pbl pbl.bin --exe EXE.ZIP --data DATA.ZIP --as-built IPC.abt
```

With no files the checker reports the synthetic test. For application-only input, omit the PBL and add `--application-only`. The [CLI report](../full_emulator/src/inputs.rs) includes the selected path through reset, entry word, normalized slots, file sizes, CRC32 and peer wire rates. A source labeled **Erased** has no supplied bytes. **Unknown** marks the absent optional boot ROM. A short graphics image shows its actual length before the erased tail is appended. An EEPROM checksum uses normalized physical bytes, including when the source is logical or As-Built.

The [Mac editor](../full_emulator/macos/InputCheck.swift) starts a separate local worker for this check. It neither applies the edited profile nor closes or steps the original session. An already running session can still advance on its own. An unaligned entry or an entry into a missing image produces an observation. It never repairs the word. The check stops before CPU execution and before opening capture outputs. Passing means the inputs could be loaded. A guest can subsequently remain in its bootloader or encounter a fault.

## Direct Ford ZIPs

Choose a ZIP in the same primary loader, application or graphics picker where a VBF would go. For a combined archive, select it separately for each intended slot. No member is written to disk and no slot is chosen implicitly. To reuse the format reader without a file system, call `images::decode_vbf_zip(&bytes, slot)`. It returns the same normalized bytes as `images::decode_vbf`.

1. The [ZIP reader](../packages/images/src/archive.rs) reads the final directory, walks members with a case-insensitive `.vbf` suffix and skips non-VBF files and AppleDouble `._` sidecars. It reads member names as labels, never as filesystem destinations.
2. It checks the selected records against their local headers, verifies sizes and ZIP CRC32, and supports ordinary stored and [raw DEFLATE](../packages/images/src/archive/inflate.rs) data, including archives with or without a streaming descriptor signature. The code follows [PKWARE APPNOTE sections 4.3.7–4.3.16](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) and [RFC 1951](https://www.rfc-editor.org/rfc/rfc1951.html#section-3.2).
3. Each candidate must have a readable supported header. The `sw_part_type` declaration selects the requested role even if the member has been renamed. Zero matches or multiple matches are import errors. Choose an individual VBF to disambiguate. The chosen VBF still passes through the same ECU, address, DFI and record validation as an unzipped file.

[INPUT-03](restrictions.md) documents the format and size limits. This reader handles ordinary single-disk ZIPs. ZIP64, encrypted members and other compression methods are unsupported. The host accepts archives up to 64 MiB, VBF members up to 20 MiB and a declared aggregate of 60 MiB across all VBF candidates. These limits do not change emulated storage sizes or bus transfers.

The local AK program archive and RJ graphics archive produced the same normalized bytes, first application-only LCD, CAN report and PWM report as their standalone VBF files. A combined archive with renamed members also matched. In a separate four-second run with the supplied PBL, both input paths stayed in PBL and SRAM. See [the boot comparison](boot_cases.md).

### Image formats

[VBF handling](../packages/images/src/vbf.rs) accepts the tested FR33 v2 layout with ECU 720, slot-appropriate EXE, DATA or PBL types, big-endian record fields and DFI 0 or 0x10. It verifies CRC32 over stored records, expands LZSS when necessary and checks CRC16 over decoded records. A single contiguous image is assembled by absolute address. Only the EXE and DATA kinds have been exercised with local production files. Firmware compatibility cannot be inferred from a valid file CRC. An installed AJ EXE and RH DATA were used for PBL reset tests. AK EXE and RJ DATA reached a menu in application-only mode. A [120-second strict run](boot_cases.md#distribution-vbf-versus-installed-bytes) with the supplied PBL stayed in the PBL and SRAM ranges. Loading a VBF and executing its application from reset are separate checks.

[As-Built handling](../packages/images/src/forscan.rs) accepts compact 720G text and the observed AS_BUILT_DATA XML subset with LABEL and CODE elements. Each of six configuration blocks has two checksummed rows. Only the 48 option bytes are used. The fixture stores redundant words using the observed FR33 mapping. An As-Built save does not reproduce an odometer, individual preferences or service history. The initial implementation leaves all other words erased.

[Microwire](../packages/ipc_core/src/fr33/eeprom.rs) processes pin transitions and exposes a copy through `Eeprom::snapshot`. Writes remain in the virtual chip across controller resets within the process. This bench has no automatic writeback to disk. Use [virtual EEPROM copies and timing reports](eeprom.md) to start another session with the changed words. The CLI never edits the source files. Preserve a run's initial inputs separately when comparing observations.

### Optional MCU boot memory

The controller’s internal boot ROM and the user-supplied PBL are separate inputs. [PXD10RM table 2-1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=73) reserves a 16 KiB address window through the last byte of the address space. [Section 6.4](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=160) specifies 8 KiB of ROM beginning at 0xFFFFC000. The hardware behavior of the upper half has not been measured here.

Use the **MCU boot ROM** field or `--boot-rom` with an authorized raw file. The 8 KiB input ends at 0xFFFFDFFF. It does not imply a repeated mapping through 0xFFFFFFFF. A complete 16 KiB file supplies both halves. Unavailable bytes cause a `MissingImage` model stop, including in compatibility mode. The observer returns no value for missing ROM. Writes return a read-only fault. The supplied image can be read or executed by guest code. Its presence never redirects reset, replaces the required PBL or simulates the internal boot sequence.

The regular AJ/RH run did not require this input. It matters in a [missing-DATA experiment](boot_cases.md) where the guest reached the final byte of the address space. All tests of supplied boot window contents use synthetic data. No controller ROM is distributed or assumed.
