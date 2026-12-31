# Ford 2015 IPC Emulator release notes

## 0.1.0-beta.1

First developer beta for the analog Mustang FR33 cluster. The primary desktop target is Apple Silicon running macOS 14 or newer. The command-line bench and library packages are Rust. Users supply their own authorized files.

- Start with synthetic color bars, enter an application without a PBL or run the supplied primary loader from reset.
- Load raw images, supported Ford VBF and ZIP packages, logical or physical EEPROM, selected FORScan As-Built formats and optional internal data flash.
- Inspect firmware display output, GT and GT350 dials, steering wheel inputs, simulated modules, lighting, power events and two virtual CAN wires.
- Use the Mac virtual serial port for local testing. Checkpoint sessions, record and replay virtual CAN, inspect registers and run scripted scenarios.
- Review files before applying a profile. View boot evidence and copy a report that excludes paths, raw telemetry and vehicle contents. The CLI includes --version and --boot-status.

### Optional GT example

Choose **GT example** on the EEPROM row in Firmware Profile or pass `--eeprom-example gt`. The example starts at 4.3 mi with GT equipment settings, Purple lighting and no VIN. The standalone logical image is included in Examples in the Mac ZIP and example_assets/2015_mustang_gt in source. Existing files and the erased default are unchanged. For emulator use only.

### Opening the Mac ZIP

This Apple Silicon beta requires macOS 14 or later. It is ad-hoc signed and has no Apple notarization. Verify the original ZIP against the matching SHA256SUMS entry before opening. Move the complete app to Applications. If macOS cannot verify the developer or check for malware, and you trust the verified download, follow [Apple’s instructions](https://support.apple.com/en-us/102445) under **System Settings → Privacy & Security → Open Anyway** for this app. Stop if the checksum differs or macOS reports damage or malware. **Quick Start.html** in the download includes the full steps.

### Ford reference files

Use **Help → Ford Firmware…** or open [Ford Calibration Files](https://www.motorcraftservice.com/Calibration). Select country and language if requested. From Home use **Site Features → Calibration Files**. Sign in to Ford if prompted. Look up `FR33-14C026-AK` for Application and `FR33-14C088-RJ` for Graphics, one at a time without extensions. Ford controls access and availability. For the offline reference test, select **Application only** and the experimental **Unused slots** model. Only the two ZIP or VBF inputs are needed to try that route.

### Known limits

Strict currently predicts a reset during the tested AJ/RH startup. The Unused slots experiment permits the reference menu under 217 assumed peripheral writes. The tested AK/RJ distribution pair reached a menu in Application only with Unused slots. The reference PBL did not start that distribution pair during the 120-second Strict comparison.

These observations do not establish hardware equivalence. Timing, MCU variant, retention, signals and high-rate adapter delivery remain provisional. The local serial device is a pseudo-terminal. FORScan As-Built supplies configuration only. The app never connects to a real vehicle.

### Review builds

The source tree uses an MIT license for the project's original code. No Ford firmware, original EEPROM dumps or personal identifiers are included. The local Mac build is ad-hoc signed. Public Developer ID signing and notarization are pending. Source builds need Rust 1.88 or newer and the platform linker. On a Mac use Apple's Command Line Tools.
