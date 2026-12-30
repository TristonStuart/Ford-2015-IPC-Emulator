# Establishing what a run proves

## Without firmware

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo run --release --locked --offline -- --frame synthetic.bmp
```

The synthetic program has a reset vector, a short VLE instruction stream, an RGB565 pixel region and a terminal loop. Expect one 480 × 272 layer, 122,820 non-background pixels and no compatibility fallback. This tests instruction execution through register writes and rendering. It does not simulate a vehicle menu.

The tests include negative cases for missing or invalid image slots, malformed containers, unknown instructions, partial transfers, a blank LCD, strict MMIO, interrupted EEPROM operations and reset. The replay test runs with different slice sizes and passive observers, then compares the final registers, clock and pixels. This is deterministic replay of the same initial state, not a snapshot file format.

## Local board comparison

Set the file names below to the appropriate local inputs. Use an empty output directory to avoid collisions.

```sh
cargo build --release --locked --offline
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --trace-aj --mmio-report strict.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --compat --until-screen --frame first.bmp --mmio-report fallback.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --compat --until-screen --idle-ms 500 --keys right,down,down --frame gauges.bmp
```

1. Start in strict mode. Identify the first unsupported operation and whether it was a fetch, memory access or peripheral operation. A model stop is distinct from a guest reset. A failed file import did not exercise the CPU.
2. If using compatibility mode, label every result accordingly. Save the MMIO report. Compare clocks, instruction count, milestones, interrupt count, mailbox traffic, DMA, chip transactions, layer count and final image. Compare evidence at multiple points instead of relying on a single screenshot.
3. Repeat the same inputs with and without `--trace-aj`, then compare files. A different label set should never affect firmware state. Compare the first frame again at 1×. If outputs differ, investigate determinism before timing.
4. From the tested initial highlight, use `down,down,right` for Track Apps or `down,down,down,right` for Driver Assist. A different profile may produce other options or alerts. Use a fresh machine for each case.
5. Check a blank-screen experiment separately. A PBL alone, without EXE, is a supported input. Use `--steps 16000000` with no display-dependent criterion. Budget completion provides no evidence of whether any external client would receive a reply.

### Interpreting results

- **PASS** applies only to a named check with an expected result.
- **MODEL STOP** describes an unsupported CPU or hardware operation. The CLI returns a failure code with the reason.
- **INCONCLUSIVE** identifies an unverified hardware conclusion. Compatibility runs can successfully produce output and still be inconclusive. A requested but unmet first-screen criterion returns failure.
- A completed host observation returns success. Automation must examine the reported model gaps before drawing a hardware conclusion.

If a local test disagrees with physical measurements, record the revision pair, board assumptions, stimulus, virtual cycle, last observed event and capture method. Keep original captures and identifiers private.
