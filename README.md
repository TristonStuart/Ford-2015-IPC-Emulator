# Ford-2015-IPC-Emulator

**v0.1.0-beta.1** · [Five-minute setup](docs/first_run.md) · [Firmware compatibility](docs/compatibility.md) · [Release notes](CHANGELOG.md) · [Reporting a problem](docs/reporting.md)

A Rust emulator for the 2015 Mustang FR33 cluster with a native Mac desktop and a portable command-line bench. Both run the same PowerPC VLE core, virtual peripherals and vehicle. The display comes from the firmware’s own display layers.

## Mac download and first launch

Use the **mac-arm64 ZIP** from [this project's Releases](https://github.com/TristonStuart/Ford-2015-IPC-Emulator/releases) on **Apple Silicon, macOS 14 or later**. It includes the app, worker and illustrated **Quick Start.html**. No Rust or Xcode installation is needed for that ZIP.

**This beta is ad-hoc signed and has no Apple notarization.** Before opening, verify the ZIP against the matching `SHA256SUMS` entry. Move the whole app to Applications. If macOS only reports that it cannot verify the developer or check for malware, and you trust the verified download, follow [Apple’s instructions](https://support.apple.com/en-us/102445) in **System Settings → Privacy & Security → Open Anyway** for this app. Stop if the checksum differs or macOS reports damage or malware. See [step-by-step Mac installation](docs/first_run.md#install-the-mac-zip).

Choose **LCD self-test → Apply**, then press the ignition button to see color bars. No vehicle files are needed.

## Get the two Ford files

Use **Ford firmware…** in the boot chooser or **Help → Ford Firmware…**. Open [Ford’s Calibration Files](https://www.motorcraftservice.com/Calibration) in your browser. Choose your region and language and sign in if asked. Look up the IDs separately without extensions.

| Firmware Profile slot | Ford file ID | Example download |
| --- | --- | --- |
| Application (EXE) | `FR33-14C026-AK` | `FR33-14C026-AK.ZIP` |
| Graphics (DATA) | `FR33-14C088-RJ` | `FR33-14C088-RJ.ZIP` |

Choose **Application only**, select both ZIPs or VBFs in the indicated slots, then explicitly choose **Unused slots → Review inputs → Apply**. Press the ignition button. Return acknowledges an OK prompt. The tested pair reached the main menu without a PBL, EEPROM or data flash dump. **Strict** remains the default. Unused slots is an experimental register assumption.

These are examples for the offline FR33 emulator. Ford controls access and file availability. [Ford download steps and troubleshooting](docs/first_run.md#get-firmware-from-ford) · [Compatibility and limits](docs/compatibility.md)

### Optional Mustang GT EEPROM

Choose **GT example** in the EEPROM row of Firmware Profile, or use `--eeprom-example gt` with your own firmware. The [synthetic logical chip](example_assets/2015_mustang_gt/README.md) starts at 4.3 mi, has Purple gauge and cabin lighting and contains no VIN. It preserves the tested GT option settings. Leave the row empty for the original erased-chip behavior.

## Build from source

Install [stable Rust](https://rust-lang.org/tools/install/) and the platform linker. On macOS, install Xcode Command Line Tools if missing.

**Mac desktop** · Run `./build-mac.command` from the source directory. The [desktop guide](docs/desktop.md) covers ignition, the wheel, checkpoints and the hardware monitor. See [power and wake](docs/power.md) for a complete ignition cycle.

**Portable bench** · Run from the workspace root

```sh
cargo run --release
```

There are **no external Cargo dependencies**. The bundled test program draws color bars through the emulated display controller. Expect `PASS synthetic CPU and LCD`. Run the [13-check scenario](docs/scenarios.md) with `cargo run --release -- --scenario example_assets/scenarios/lcd.ipc`. To see the result, run `cargo run --release -- --frame self-test.bmp` and open the BMP. The output path must be new.

## Run a cluster

Supply your own local files. The Mac app and CLI both accept [raw images, VBF and Ford ZIP packages](docs/load_firmware.md). Check the selected slots with **Check inputs** or `--check-inputs` before starting. The only tracked chip image is the reviewed synthetic GT example. No Ford firmware, original vehicle dumps, private captures or prebuilt application is in Git. The bench never opens a physical vehicle interface.

```sh
# A full reset. Strict register coverage is the default.
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --trace-aj --trace-clocks

# Run the same reset in the explicit unused-slot experiment with a logical EEPROM.
cargo run --release -- --assume-unused-writes --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --until-screen --frame menu.bmp --mmio-report registers.csv --pwm-report pwm.csv

# No PBL. Check the distribution files, then try the application-only entry.
cargo run --release -- --application-only --exe EXE.ZIP --data DATA.ZIP --as-built IPC.abt --check-inputs
cargo run --release -- --application-only --exe EXE.ZIP --data DATA.ZIP --as-built IPC.abt --assume-unused-writes --until-screen --frame application.bmp
```

**Current boot coverage.** The original PBL reaches AJ application main in strict mode. A store to `0xC3FA0020` then triggers checkstop and the reset controller restarts the original PBL. The [selected channel map disagrees with the firmware's initialization writes](docs/emios.md#why-strict-mode-restarts). This reset loop is a model prediction awaiting physical confirmation.

**Distribution images.** In a [boot comparison](docs/boot_cases.md), the AK/RJ VBF pair reached the menu in application-only mode. With the supplied PBL, 120 modeled seconds passed without an instruction fetch from application flash. The PBL remained responsive to Tester Present. Use `--trace-regions` to distinguish these cases with your files.

**First screen.** The AJ/RH menu renders with `--assume-unused-writes`. This experimental profile records 217 writes to absent peripheral slots and leaves unrelated coverage checks enabled. Broader `--compat` handling remains available. See [the three bus models](docs/board_profiles.md). The [validation notes](docs/validate_accuracy.md) explain what was checked and how to repeat it.

- Open **Processor → Devices** to [pin and compare peripheral registers](docs/debugger.md#device-registers) across a step, reset or checkpoint. Save all six groups to CSV or use `devices on` in a scenario.
- Use **Processor → Events** on the Mac or `--event-report events.csv` to keep the [latest clock, reset, bus and LCD transitions](docs/debugger.md#event-history).
- Use `--mmio-report` to distinguish unknown register accesses from modeled transfer errors. `--pwm-report` exports active and pending duty and period values, edge counts and pin assignments. See [reading a run](docs/emios.md#reading-a-run).
- `--trace-clocks` records changes at instruction boundaries. `--crystal-hz 0` removes the external source for a fault experiment. The defaults of 4 MHz and 200 µs PLL acquisition are assumptions. Override them with `--crystal-hz` and `--pll-lock-us`.
- Without `--until-screen`, the host runs to the instruction budget, including when the LCD stays black. Use `--steps 16000000` to set that budget explicitly.
- Add `--idle-ms 500 --keys right,down,down` after `--until-screen` to visit Gauge Detail on the tested configuration. The guest determines where each switch leads.
- Compare `--timing fixed`, `--timing core` and `--timing board` with a common `--run-ms 4000` budget. The [timing results](docs/timing.md) include the clock assumptions and measured differences.
- Use `--no-decode-cache` to compare against fresh decoding of every instruction. The [performance checks](docs/performance.md) compare complete output traces.
- Use `--speed 1` for real-time pacing or `--speed 2` for double speed. The default is unrestricted. Clock and device timing are provisional.
- Run `cargo run --release -- --help` for all host options. Use `--version` to identify a build and `--boot-status` to observe application execution and LCD status.

## Navigate

| Goal | Start here |
| --- | --- |
| Choose a firmware combination | [First run](docs/first_run.md) · [Tested combinations](docs/compatibility.md) |
| Explain a blank display or file error | [Boot diagnostics and reports](docs/reporting.md) |
| Rehearse a release locally | [Package and verify](docs/releasing.md) |
| Operate the Mac app | [Desktop controls](docs/desktop.md) |
| Build a custom GUI or automate experiments | [Session protocol](docs/session.md) |
| Build or check a change | [Build guide](docs/build_full_emulator.md) |
| Understand the CPU, board and timeline | [Architecture](docs/architecture.md) |
| Understand firmware inputs and polarity | [Load firmware](docs/load_firmware.md) · [EEPROM copies and timing](docs/eeprom.md) · [Code banks](docs/code_flash.md) · [Internal data flash](docs/data_flash.md) |
| Attach a virtual serial client | [OBDX FT emulation](docs/adapter.md) · [Pins 3/11 and CAN1](docs/adapter.md#connector-routing) |
| Inspect running and paused devices | [Peripheral clocks](docs/clocks.md) · [CPU and board timing](docs/timing.md) |
| Run a named test with assertions and captures | [Plain-text scenarios](docs/scenarios.md) · [In-process Rust client](full_emulator/examples/embedded_session.rs) |
| Inspect both virtual CAN buses | [CAN traffic and timing](docs/can.md) · [Recorded input](docs/recordings.md) |
| Run firmware acceleration and brake tests | [Signals → Drive](docs/driving.md) · [Reusable vehicle ramps](packages/vehicle/src/drive.rs) |
| Trace memory transfers and I²C | [DMA and I²C](docs/dma.md) |
| Check instruction and exception coverage | [Processor package](docs/processor.md) |
| Pause on a reset, interrupt or instruction | [Processor debugger](docs/debugger.md) |
| Trace display timing and layer selection | [Color LCD and scanout](docs/display.md) |
| Adjust temperatures, manifold pressure, supply and fuel senders | [Sensors and warning inputs](docs/sensors.md) |
| Change gauge and cabin lights, check the two drivers and follow the CAN request | [Gauge lighting and MyColor](docs/lighting.md) · [Day and night](docs/lighting.md#day-and-night) |
| Inspect PWM outputs and the digital sound line | [eMIOS and sound](docs/emios.md) |
| Reuse just one part | [Packages and API](docs/use_packages.md) |
| Judge a result | [Hardware status](docs/hardware_coverage.md) · [Restrictions and assumptions](docs/restrictions.md) |
| Compare two local workers | [Repeatable drive and reply comparison](docs/performance.md#repeat-a-drive-or-compare-builds) |
| Reproduce checks and timings | [Validation](docs/validate_accuracy.md) · [Performance](docs/performance.md) |
| Continue development | [Development log](docs/development_log.md) · [Agent guide](AGENTS.md) |

Independent research software. The [MIT license](LICENSE) covers original project source. Firmware and vehicle files are separate inputs.
