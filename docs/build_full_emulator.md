# Build the emulator

The [synthetic scenario](scenarios.md#first-check) checks the compiled host without any private files. On an existing build, run `target/release/full_emulator --scenario example_assets/scenarios/lcd.ipc`.

On macOS, run `./build-mac.command` to compile and open the [desktop app](desktop.md) or `./build-mac.command --build-only` to create just the bundle. It uses the system Swift compiler and native frameworks. The remaining commands apply to the standalone Rust bench.

The Mac builder uses the system ImageIO framework to create a multi-resolution icon. It needs no image assets or icon conversion app. The bundle is locally ad-hoc signed. The project does not distribute an Apple-notarized installer.

Use stable Rust 1.88+ with Cargo. [Rustup](https://rust-lang.org/tools/install/) installs the toolchain. A native linker is required. Apple Silicon macOS is the primary development host. The source contains no browser runtime, JavaScript, or third-party Cargo packages.

From the workspace root, `cargo run --release` builds the application and runs the synthetic test. Once Rust is installed, the project builds offline. The command below is also the reproducibility check.

```sh
cargo build --release --workspace --locked --offline
cargo test --workspace --locked --offline
cargo run --release --locked --offline -- --frame test.bmp
```

The executable is `target/release/full_emulator` or `full_emulator.exe` on Windows. Use a fresh path for every output. No input is ever opened for writing. Run from the workspace root for the examples, or run the executable directly with absolute paths.

The default workspace target is the bench. `cargo test` without `--workspace` tests only that default target. For a focused change use `cargo test -p e200` or the corresponding package name. For GUI development, keep window and native file handling code in the full application, separate from the portable simulator.

For a double-click self-test on Mac, open **build.command**. It builds the release target and opens a new synthetic LCD image in Preview. The Windows **build.bat** builds the same command-line program and runs its self-test. Pass arguments from a terminal to use either launcher with local firmware. For platform-specific verification and the local review packaging steps see [release checks](releasing.md).
