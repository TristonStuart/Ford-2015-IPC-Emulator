<h1 align="center">Ford 2015 Mustang IPC Emulator</h1>

<p align="center">
  <a href="https://github.com/TristonStuart/Ford-2015-IPC-Emulator/releases/tag/v0.1.0-beta.1"><img alt="Release v0.1.0-beta.1" src="https://img.shields.io/badge/release-v0.1.0--beta.1-1769aa"></a>
  <a href="https://github.com/TristonStuart/Ford-2015-IPC-Emulator/actions/workflows/rust.yml"><img alt="Rust bench build and tests" src="https://github.com/TristonStuart/Ford-2015-IPC-Emulator/actions/workflows/rust.yml/badge.svg?branch=main"></a>
  <a href="docs/build_full_emulator.md"><img alt="Rust 1.88 or newer" src="https://img.shields.io/badge/Rust-1.88%2B-b45309"></a>
  <a href="docs/desktop.md"><img alt="macOS 14 or newer on Apple Silicon" src="https://img.shields.io/badge/macOS-14%2B%20%C2%B7%20Apple%20Silicon-424a53"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-26734d"></a>
</p>

<p align="center">
  <a href="https://github.com/TristonStuart/Ford-2015-IPC-Emulator/releases/tag/v0.1.0-beta.1"><strong>Download for Mac</strong></a> ·
  <a href="docs/build_full_emulator.md">Command line</a> ·
  <a href="docs/first_run.md">First run</a> ·
  <a href="docs/compatibility.md">Tested firmware</a> ·
  <a href="docs/use_packages.md">Use the Rust crates</a>
</p>

An open-source, accuracy-forward Ford IPC emulator designed off of real IPC firmware to aid in testing and development on Ford’s IPC modules.
<p align="center">
  View IPC PBL, EXE + DATA, and OBD2 Flashing: <a href="https://github.com/TristonStuart/Ford-2015-IPC-FlashingResources"><strong>IPC Flashing Resources</strong></a>
</p>

![Mustang GT cluster running in the Mac app at 5,400 RPM and 58 mph with purple MyColor lighting and Gauge Detail on the LCD](https://github.com/user-attachments/assets/6743128c-41ab-466b-8831-64720b3ffba2)

*Mustang GT at 5,400 RPM and 58 mph. Ford’s AK/RJ firmware is running in **Application only** mode with the GT example EEPROM and simulated vehicle inputs.*

## About the project

The emulator runs your firmware on a model of the FR33’s processor and peripherals. You can boot from reset with your own primary bootloader or start the application directly. The [virtual vehicle](packages/vehicle) simulates CAN traffic from the PCM, BCM, ABS and other modules. You can also [replay a CAN recording](docs/recordings.md).

When you press **OK** on the virtual steering wheel, the [steering column module](packages/vehicle/src/sccm.rs) sends a CAN frame. The cluster firmware handles the button press and draws the menu. These three images came straight from the 480 × 272 LCD framebuffer.

<p align="center">
  <a href="https://github.com/user-attachments/assets/b2c1c912-68f0-4ae9-80c7-de8a367135c8"><img src="https://github.com/user-attachments/assets/b2c1c912-68f0-4ae9-80c7-de8a367135c8" width="32%" alt="Main Menu with Gauge Mode, Trip/Fuel, Track Apps, Driver Assist and Settings"></a>
  <a href="https://github.com/user-attachments/assets/1c95d756-ec45-4076-8721-b43427c18c05"><img src="https://github.com/user-attachments/assets/1c95d756-ec45-4076-8721-b43427c18c05" width="32%" alt="Oil Temp gauge in Gauge Mode"></a>
  <a href="https://github.com/user-attachments/assets/a4d5b8ba-d229-438d-b536-fb43382980c1"><img src="https://github.com/user-attachments/assets/a4d5b8ba-d229-438d-b536-fb43382980c1" width="32%" alt="Track Apps accelerometer showing simulated lateral and longitudinal acceleration"></a>
</p>

The **standalone emulator** runs from the [command line](docs/build_full_emulator.md) on Windows, Linux and macOS. The [desktop interface](docs/desktop.md) shown above is currently available for macOS. It draws the GT or GT350 dials and moves the needles using the emulated motor outputs.

Both interfaces use the same [Rust libraries](docs/use_packages.md). You can embed the whole cluster in a test rig, build your own interface or use individual components like the [CAN bus](packages/can) and [virtual OBDX FT adapter](docs/adapter.md).

<details>
<summary>See the vehicle controls and live cluster display</summary>

![Signals tab with the virtual PCM set to 98 degrees Celsius and the cluster reporting 208 degrees Fahrenheit](https://github.com/user-attachments/assets/507efc1a-4193-4a1f-a604-96451eb0d0f6)

</details>

## macOS desktop setup

On an Apple Silicon Mac with macOS 14 or later, download the **mac-arm64 ZIP** from [Releases](https://github.com/TristonStuart/Ford-2015-IPC-Emulator/releases/tag/v0.1.0-beta.1). You won’t need Rust or Xcode. This beta is ad-hoc signed and **isn’t notarized by Apple**. [Verify the download before opening it](docs/first_run.md#install-the-mac-zip).

**No firmware yet?** Choose **LCD self-test → Apply** and press the ignition button. The included test program should draw color bars.

### Run the cluster shown above

Download the firmware separately from [Ford’s Calibration Files site](https://www.motorcraftservice.com/Calibration). Search for each ID without the file extension. You can copy both from **Help → Ford Firmware** in the app. Ford may ask you to sign in.

| Profile slot | Ford file ID |
| --- | --- |
| Application (EXE) | `FR33-14C026-AK` |
| Graphics (DATA) | `FR33-14C088-RJ` |

1. Open **File → Firmware Profile** (⌘O) and select **Application only**. Load the ZIPs or VBFs in the slots above. Leave **Data flash** empty.
2. In the EEPROM row, select **GT example**. This [synthetic EEPROM](example_assets/2015_mustang_gt/README.md) has no VIN. Choose **Unused slots** (experimental), then **Review inputs → Apply**.
3. Press the ignition button once for power and again to start the virtual engine. Press Return to dismiss prompts and use the arrow keys to navigate. For purple lighting, choose **MyColor → Night**.

[Setup walkthrough](docs/first_run.md#get-firmware-from-ford) · [Raw images and FORScan backups](docs/load_firmware.md) · [Keyboard controls](docs/desktop.md#controls)

## For developers

You’ll need [Rust 1.88 or newer](https://rust-lang.org/tools/install/) and a platform linker. There are no third-party Cargo dependencies. You can run all three commands from the repository root without any Ford files.

```sh
cargo run --release
cargo run --release --example embedded_session
cargo test --workspace --locked --offline
```

Look for `PASS synthetic CPU and LCD` after the first command. To build the Mac app, install Xcode Command Line Tools and run `./build-mac.command`.

If you’re writing a front end, start with [embedded_session.rs](full_emulator/examples/embedded_session.rs). It runs to the first LCD scan, saves a checkpoint, restores it and steps one instruction. The [debugger](docs/debugger.md) supports breakpoints, single-stepping and register inspection.

| Task | Start here |
| --- | --- |
| Embed the emulator | [Machine](packages/ipc_core/src/machine.rs) · [Bench](full_emulator/src/bench.rs) · [Session](full_emulator/src/session/mod.rs) |
| Drive it from another language | [Session protocol](docs/session.md) · [Example client](full_emulator/examples/session_drive.rs) |
| Add a module or adapter | [Vehicle](packages/vehicle) · [CAN](packages/can) · [OBDX FT](packages/obdx_ft) |
| Model another cluster | [Processor](packages/e200) · [Peripherals](packages/mpc5606s) · [FR33 board](packages/ipc_core/src/fr33) |
| Change the visuals | [LCD renderer](packages/display) · [Mac interface](full_emulator/macos) |
| Investigate a failure | [Scenarios](docs/scenarios.md) · [Debugger](docs/debugger.md) · [Bug reports](docs/reporting.md) |

## Accuracy and known limits

I’ve only tested the FR33. Other clusters from the same generation may need changes to the board model.

If you’re investigating a boot failure, use **PBL reset** with your primary bootloader. **Application only** skips it. That’s how I got the screens above. In a [separate test with the reference bootloader](docs/boot_cases.md), the same AK/RJ application still hadn’t started after 120 seconds of emulated time.

**What does “Slots 217” mean in the screenshot?** During startup the firmware wrote to 217 distinct addresses missing from the emulator’s register map. The experimental **Unused slots** model acknowledged those writes and discarded the values. In [reference tests](docs/compatibility.md), the default **Strict** model predicted a reset on a write to `0xC3FA0020`. [How the real chip handles these writes](docs/board_profiles.md) is still an open question.

Open **View → Boot Diagnostics** (⌘I) to check whether application code ran and whether the LCD produced a frame. Known limitations and estimates are [documented by subsystem](docs/restrictions.md) and marked in the source.

[Architecture](docs/architecture.md) · [Hardware coverage](docs/hardware_coverage.md) · [Validation](docs/validate_accuracy.md) · [Development log](docs/development_log.md) · [Release notes](CHANGELOG.md) · [Agent guide](AGENTS.md)

Independent project. The [MIT license](LICENSE) covers the original project code.
