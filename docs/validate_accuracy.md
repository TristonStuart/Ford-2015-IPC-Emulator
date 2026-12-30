# Establishing what a run proves

## Without firmware

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo run --release --locked --offline -- --frame synthetic.bmp
```

The synthetic program has a reset vector, a short VLE instruction stream, an RGB565 pixel region and a terminal loop. Expect one 480 × 272 layer, 122,820 non-background pixels and no compatibility fallback. This tests instruction execution through register writes and rendering. It does not simulate a vehicle menu.

The tests include negative cases for missing or invalid image slots, malformed containers, unknown instructions, partial transfers, a blank LCD, strict MMIO, interrupted EEPROM operations and reset. The replay test runs with different slice sizes and passive observers, then compares the final registers, clock and pixels. The [session tests](../full_emulator/tests/session.rs) also save and restore a running bench, including a pending frame and queued wheel tap.

## Local board comparison

Set the file names below to the appropriate local inputs. Use an empty output directory to avoid collisions.

```sh
cargo build --release --locked --offline
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --trace-aj --trace-clocks --steps 2000000 --mmio-report strict.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --compat --until-screen --frame first.bmp --mmio-report fallback.csv --pwm-report pwm.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --compat --until-screen --idle-ms 500 --keys right,down,down --frame gauges.bmp
```

1. Start in strict mode. Record the first stop, its operation and the fault type. A modeled transfer error and an unimplemented register are separate outcomes. A model stop is distinct from a guest reset. A failed file import did not exercise the CPU.
2. If using compatibility mode, label every result accordingly. Save the MMIO report. Compare clocks, instruction count, milestones, interrupt count, mailbox traffic, DMA, chip transactions, layer count and final image. Compare evidence at multiple points instead of relying on a single screenshot.
3. Repeat the same inputs with and without `--trace-aj`, then compare files. A different label set should never affect firmware state. Capture the PWM CSV to a fresh path and compare that file too. Compare the first frame and signal counts again at 1×. If outputs differ, investigate determinism before timing.
4. From the tested initial highlight, use `down,down,right` for Track Apps or `down,down,down,right` for Driver Assist. A different profile may produce other options or alerts. Use a fresh machine for each case.
5. Check a blank-screen experiment separately. A PBL alone, without EXE, is a supported input. Use `--steps 16000000` with no display-dependent criterion. Budget completion provides no evidence of whether any external client would receive a reply.

### Repeat the startup checks

Use the PBL-only case to separate a host instruction budget from a display criterion. For the missing-source case, leave the original firmware inputs in place and vary only the clock profile.

```sh
target/release/full_emulator --pbl pbl.bin --steps 16000000 --trace-aj --trace-clocks --mmio-report pbl-only.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --crystal-hz 0 --steps 1000000 --trace-clocks --trace-aj
```

These observations apply to the local FR33 AJ/RH pair and logical EEPROM at this checkpoint. Internal data flash was absent and read as erased. A different build may use other addresses. The AJ trace names are passive annotations.

| Experiment | Expected in this model |
| --- | --- |
| Full reset, strict | In 2,000,000 attempts expect 1,999,997 retired instructions and 3 checkstop resets. The only transfer-error address is `0xC3FA0020` at PC `0x000884EE`, MSR zero. A completed budget here represents a repeating reset path. |
| PBL only, strict | The 16 million instruction budget completes with one clock transition, zero resets, no active LCD, and a header-only MMIO CSV. |
| External crystal absent, strict | After one million instructions, 16 MHz and `WaitingForSource`. No completed transition or application entry. The modeled wait could be affected by a different watchdog configuration. |
| Full reset, compatibility | Populated [scan 87](display.md) with 11 layers. 49,779,614 retired instructions in 3,125.612 modeled ms with the [generated ABS inputs](driving.md). 11 unmodeled LINFlex1 addresses and 206 transfer errors. Nine active PWM rows and SGL output assigned to pad 40. |

See [the eMIOS analysis](emios.md) for the access counts, device-map uncertainty and expected signal selection. The narrower [Unused slots experiment](board_profiles.md) logged 217 assumed writes and no other fallback on the tested images. The MMIO CSV includes two additional columns after the previous three. Compare counts by `kind` before comparing addresses across versions.

The clock trace samples at instruction boundaries. A short internal stage can start and finish in one instruction. The [clock tests](../packages/mpc5606s/tests/clocks.rs) also advance individual deadlines so each stage can be inspected separately. The [timer tests](../packages/mpc5606s/tests/system_timer.rs) cover a wrap, simultaneous matches and mid-interval changes. [Interrupt and pin tests](../packages/mpc5606s/tests/io.rs) cover acknowledge side effects, masking and watchdog sequencing. The [ADC tests](../packages/mpc5606s/tests/analog.rs) check that a read before conversion completion cannot return a fabricated valid sample.

See [the boot cases](boot_cases.md) for missing images, the distribution files and the blank-display comparison with a virtual serial peer.

### Interpreting results

- **PASS** applies only to a named check with an expected result.
- **MODEL STOP** describes an unsupported CPU or hardware operation. The CLI returns a failure code with the reason.
- **INCONCLUSIVE** identifies an unverified hardware conclusion. Compatibility runs can successfully produce output and still be inconclusive. A requested but unmet first-screen criterion returns failure.
- A completed host observation returns success. Automation must examine the reported model gaps before drawing a hardware conclusion.

If a local test disagrees with physical measurements, record the revision pair, board assumptions, stimulus, virtual cycle, last observed event and capture method. Keep original captures and identifiers private.
