# Ford-2015-IPC-Emulator

A Rust emulator for the 2015 Mustang FR33 instrument cluster. The first milestone is a **headless bench**. It executes PowerPC VLE instructions, advances a virtual board, runs a parked vehicle model and captures the firmware's actual display layers. The future desktop UI will live under `full_emulator`.

## First run

Install [stable Rust](https://rust-lang.org/tools/install/) with the normal platform linker. On macOS, install Xcode Command Line Tools if missing. From this folder run

```sh
cargo run --release
```

There are **no external Cargo dependencies**. The bundled test program draws color bars through the emulated display controller. Expect `PASS synthetic CPU and LCD`. To see the result, run `cargo run --release -- --frame self-test.bmp` and open the BMP. The output path must be new.

## Run a cluster

Supply your own local files. No firmware, vehicle data, saved captures or prebuilt binary is in Git. The bench never opens a physical vehicle interface.

```sh
# A full reset. Strict register coverage is the default.
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --trace-aj

# Run the same reset in explicit compatibility mode with a logical EEPROM.
cargo run --release -- --compat --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --until-screen --frame menu.bmp --mmio-report registers.csv

# No PBL. Use the separate application-only entry and unzipped VBF records.
cargo run --release -- --application-only --exe EXE.vbf --data DATA.vbf --as-built IPC.abt --compat --until-screen --frame application.bmp
```

**Important for interpretation.** The original FR33 test set currently stops in strict mode on an unsupported register read at `0xC3FE0000`. Compatibility mode permits provisional register storage and records the addresses. It reached the first screen on the local AJ/RH set with 923 unmodeled addresses. Matching the LCD is a useful regression check. Hardware equivalence remains inconclusive.

- Without `--until-screen`, the host runs to the instruction budget, including when the LCD stays black. Use `--steps 16000000` to set that budget explicitly.
- Add `--idle-ms 500 --keys right,down,down` after `--until-screen` to visit Gauge Detail on the tested configuration. The guest determines where each switch leads.
- Use `--speed 1` for real-time pacing or `--speed 2` for double speed. The default is unrestricted. Clock and device timing are provisional.
- Run `cargo run --release -- --help` for all host options.

## Navigate

| Goal | Start here |
| --- | --- |
| Build or check a change | [Build guide](docs/build_full_emulator.md) |
| Understand the CPU, board and timeline | [Architecture](docs/architecture.md) |
| Understand firmware inputs and polarity | [Load firmware](docs/load_firmware.md) |
| Reuse just one part | [Packages and API](docs/use_packages.md) |
| Judge a result | [Hardware status](docs/hardware_coverage.md) · [Restrictions and assumptions](docs/restrictions.md) |
| Reproduce checks and timings | [Validation](docs/validate_accuracy.md) · [Performance](docs/performance.md) |
| Continue development | [Development log](docs/development_log.md) · [Agent guide](AGENTS.md) |

Independent research software. The [MIT license](LICENSE) covers original project source. Firmware and vehicle files are separate inputs.
