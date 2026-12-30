# Repeatable bench scenarios

A scenario is a local text file. Put the firmware paths and board selection on the command line so a script can be shared without including personal paths. The runner uses the same [session commands](session.md) as the Mac desktop. It adds two host operations, `capture` and `expect`. Neither consumes a processor slot.

## First check

From the repository root, use the included synthetic VLE screen.

```sh
cargo run --release --locked --offline -- --scenario example_assets/scenarios/lcd.ipc --artifacts reports-lcd
```

Expect 13 checks. Choose a fresh directory or omit `--artifacts` on the next run. To stream commands from another process, use `--scenario -` and close stdin at the end of the script. For example, on macOS or Linux

```sh
printf 'break scan\nrun 40\nexpect width == 480\n' | target/release/full_emulator --scenario -
```

## Select a reference run

These files contain inputs and checks only. They do not contain the program under test. Use the matching board setup. A different firmware revision can legitimately produce a different result.

| Script | Inputs | What it checks |
| --- | --- | --- |
| [lcd](../example_assets/scenarios/lcd.ipc) | None | First scan, bus traffic, EEPROM and pixels after restore |
| [first-reset](../example_assets/scenarios/first-reset.ipc) | PBL, AJ EXE, RH DATA, logical EEPROM, Strict | Store operands, clock gates, reset flags, checkstop, restart address and retirement across the [disputed write](emios.md#reproduce-the-failing-store) |
| [gauges](../example_assets/scenarios/gauges.ipc) | AJ/RH, Unused slots | Wheel input, a pressure change, comparison after restore and supply-dependent display behavior |
| [day-night](../example_assets/scenarios/day-night.ipc) | AJ/RH, Purple selected, Unused slots and LED drivers | [Daylight, independent brightness and night recovery](lighting.md#day-and-night) |
| [ambient](../example_assets/scenarios/ambient.ipc) | AJ/RH with LED drivers, both colors initially Purple, ambient High, custom slot 1 at 1/5/5 | Separate [CAN requests and dial drivers](lighting.md#ambient-lighting), Low, Off, restore, custom RGB and tach-only red warning |
| [lighting](../example_assets/scenarios/lighting.ipc) | Same with LED drivers, initial Purple selection | Color change, chip writes, independently driven white channels and dimmer |
| [can-ack](../example_assets/scenarios/can-ack.ipc) | AJ/RH, Unused slots | Isolated CAN1 transmit, error counter, restored peer and deterministic retry |
| [acceleration](../example_assets/scenarios/acceleration.ipc) | AJ/RH, Unused slots | Invalid speed status, Automatic Start, 0–60 and a mid-run checkpoint |
| [countdown](../example_assets/scenarios/countdown.ipc) | Same | Staging, countdown displays and a timed launch |
| [braking](../example_assets/scenarios/braking.ipc) | Same | Missing pedal status, brake request, deceleration and return to rest |
| [bus-off](../example_assets/scenarios/bus-off.ipc) | AJ/RH, Unused slots | CAN1 transmit error, bus-off stop, distinct FlexCAN reset and deterministic replay |
| [distribution-pbl](../example_assets/scenarios/distribution-pbl.ipc) | Reference PBL, AK/RJ VBFs or ZIPs, logical EEPROM, Strict, Fixed, `--trace-regions` | [120 seconds with no application fetches](boot_cases.md#distribution-vbf-versus-installed-bytes), CAN clock, reset flags and virtual Tester Present |
| [pbl-link](../example_assets/scenarios/pbl-link.ipc) | Reference PBL alone, Strict, `--silent` | Healthy reply, transmit fault, MCU reset and fresh reply from the restarted PBL |
| [ft-routing](../example_assets/scenarios/ft-routing.ipc) | Reference PBL alone, Strict, `--silent` | [DVI protocol 4](adapter.md#connector-routing) on CAN1 with [retained PCI and padding](adapter.md#binary-receive-format), inactive CAN0 and a mismatched rate |
| [virtual-port](../example_assets/scenarios/virtual-port.ipc) | PBL alone, or working AJ/RH | Local virtual adapter and firmware-produced Tester Present reply |
| [key-off](../example_assets/scenarios/key-off.ipc) | AJ/RH, Unused slots, generated vehicle | Key-off, five-minute hold, two wake attempts and recovery of scanout and needles |

For the AJ/RH experiments, replace the local paths with your own. Keep the lighting, vehicle and timing profile consistent when comparing machines.

```sh
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --led-pair --dimmer 12 --scenario example_assets/scenarios/gauges.ipc --artifacts gauge-run
target/release/full_emulator --pbl pbl.bin --silent --scenario example_assets/scenarios/virtual-port.ipc
```

The adapter check is in process. It only interacts with the virtual CAN link. A positive reply in this run does not establish compatibility with every diagnostic request or client.

## Write a case

Use UTF-8, one command per line. Blank lines and text after `#` are ignored. Give each `capture` a unique ASCII name containing letters, digits, underscores or hyphens. The script does not evaluate shell commands.

```text
break scan
run 40
expect stopped == scan
expect populated == 1
capture first
save
run 20
expect tick > @first
expect scans > @first.scans
capture later
restore
run 20
expect tick == @later
expect lcd == @later
```

- `run N` advances modeled milliseconds. `step N` budgets processor slots. Both produce replies. A pending breakpoint can end either early. The script supplies these commands instead of `--steps`, `--run-ms`, `--until-screen`, `--keys` or `--idle-ms`.
- A command such as `set`, `save` or `restore` changes state without making a reply. Use `run 0` when a new sample is needed at the same tick. Assertions never silently use a stale sample.
- `capture name` saves the latest observation. `save` and `restore` control one whole-machine checkpoint. Captures and artifact files remain outside the checkpoint.
- `expect field operator value` accepts `==`, `!=`, `<`, `<=`, `>` and `>=`. A value can be decimal, hexadecimal with `0x`, literal text, `@name` for the same field in a capture, or `@name.field`. Ordered comparisons require integers. Missing fields, absent captures and type errors fail.
- Fields come from the [session header](session.md). Additional observations are `rows` for completed frame attempts in the slice, `hasLCD`, `populated`, `modelStop` and, if received, `serial` for the exact adapter reply in hexadecimal. A zero `pixels` field can mean an unchanged frame. Use `hasLCD` or `lcd` for display assertions.
- `expect lcd == @name` compares complete dimensions and pixels, even after an unchanged scan. `expect chip == @name` needs the same `chip` request before both boundaries. `expect csv == @name` needs a `csv` request at both boundaries. Binary comparisons also support `!=`. Missing payloads cannot compare equal.
- An unhandled model stop fails. A negative case can explicitly require `expect modelStop == 1` at the affected boundary, before any further command. An observed hardware reset is a separate event. For example a guest can reset and also have `modelStop == 0`.
- `quit` is optional. The first failed check ends the run with a nonzero exit status. The test host reports the source line and observed state. Success only means the stated expectations held for that virtual board.

## Artifacts

The caller may request a new output directory. It receives `timeline.tsv` with one row per reply, a numbered text file per capture, and a BMP for each capture with active scanout. A capture also writes any requested chip or CAN payload for that reply. A failed expectation leaves `failure.txt` and the current frame when available. The [writer](../full_emulator/src/scenario/files.rs) uses exclusive creation. The [naming rule](restrictions.md) is SCRIPT-01. On Unix the directory and files are private to their owner.

Use `--can-report` for all completed attempts across the run. A restored checkpoint can move virtual time backward. For a replayable comparison across branches, capture each branch with `csv` separately. Standard final MMIO, PWM, chip, lighting and frame exports work alongside a scenario. A script may reveal personal information through a screen, adapter response or requested memory copy. Keep results outside Git.

## Reuse

The [Rust example](../full_emulator/examples/embedded_session.rs) calls `Session::submit` and uses the returned fields, timed CAN rows and full current scan without parsing a length prefix. Run `cargo run --locked --offline --example embedded_session`. The [binary session](../full_emulator/src/session/mod.rs) calls the same methods and uses `Reply::write_to` for transport. The [scenario host](../full_emulator/src/scenario/mod.rs) owns comparisons and output. It has no control over guest branches or reset handling.
