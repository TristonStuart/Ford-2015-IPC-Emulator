# Ford 2015 IPC Emulator release notes

## 0.1.0-beta.1

First developer beta for the analog Mustang FR33 cluster. The primary desktop target is Apple Silicon running macOS 14 or newer. The command-line bench and library packages are Rust. Users supply their own authorized files.

- Start with synthetic color bars, enter an application without a PBL or run the supplied primary loader from reset.
- Load raw images, supported Ford VBF and ZIP packages, logical or physical EEPROM, selected FORScan As-Built formats and optional internal data flash.
- Inspect firmware display output, GT and GT350 dials, steering wheel inputs, simulated modules, lighting, power events and two virtual CAN wires.
- Use the Mac virtual serial port for local testing. Checkpoint sessions, record and replay virtual CAN, inspect registers and run scripted scenarios.
- Review files before applying a profile. View boot evidence and copy a report that excludes paths, raw telemetry and vehicle contents. The CLI includes --version and --boot-status.

### Known limits

Strict currently predicts a reset during the tested AJ/RH startup. The Unused slots experiment permits the reference menu under 217 assumed peripheral writes. The tested AK/RJ distribution pair reached a menu in Application only with Unused slots. The reference PBL did not start that distribution pair during the 120-second Strict comparison.

These observations do not establish hardware equivalence. Timing, MCU variant, retention, signals and high-rate adapter delivery remain provisional. The local serial device is a pseudo-terminal. FORScan As-Built supplies configuration only. The app never connects to a real vehicle.

### Review builds

The source tree uses an MIT license for the project's original code. No Ford images or personal data are included. The local Mac build is ad-hoc signed. Public Developer ID signing and notarization are pending. Source builds need Rust 1.88 or newer and the platform linker. On a Mac use Apple's Command Line Tools.
