# Recorded CAN input

The [classic CAN package](../packages/can/src/lib.rs) can play a local capture into the virtual wires. It does not open a vehicle connection. Timing, arbitration, filters, mailbox locking and interrupts are computed again by the emulator.

## Mac

### Record

Select a profile and use **File → Start or Stop CAN Recording** or ⌘L. Arm it before power on to include the complete boot. You can also start after ignition. A late capture uses the original session ticks and cannot reconstruct the earlier machine state. End the recording with the same control. The [writer](../full_emulator/macos/VirtualCapture.swift) appends complete replies in session order and closes after queued writes. Restore closes the recording to keep its timeline monotonic. Starting while paused records the column header and no extra traffic.

The short **Hardware monitor** list is a separate observer. Filtering, freezing or clearing its rows does not alter the recording. Each completed attempt is included, even if the receiver ignored it or the transmission failed. A transfer still in flight at the last recorded boundary is not included. An abrupt process exit can discard an unfinished slice. The monitor shows the final count after a clean stop. Use a fresh, private destination.

### Play

Open **Firmware Profile → Timing and buses → Choose log**. Select an emulator CAN report CSV or a compact candump file. Choose **As recorded** or route a **single-channel** file to the desired bus. The Mac uses the two configured wire rates.

With a file selected, **Mix generated frames** is off by default. The recording supplies external frames including any wheel messages. The start control begins or ends this session. The Signals page shows playback counts and the separate selector pin. When all inputs are released the processor continues to run. Use Pause, Step or a checkpoint to inspect events. In mixed mode the simulated modules and wheel remain available. Competing senders may produce duplicates.

## Portable bench

Try the [six-frame fixture](../example_assets/synthetic/README.md) without any private inputs. The [canonical CSV writer](../packages/can/src/recording/write.rs) serves the bench, the desktop and streaming session clients. For a script, request `csv` before a run or start a session with `--can-report`. See [session framing](session.md).

Create a fresh pair of file paths. Use the same inputs, profile and starting state in both commands.

```sh
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical chip.bin --assume-unused-writes --run-ms 4000 --can-report first.csv --frame first.bmp
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical chip.bin --assume-unused-writes --run-ms 4000 --replay-can first.csv --can-report replay.csv --frame replay.bmp
```

- `--replay-on 1` routes a single recorded channel to CAN1. It accepts 0 or 1. No channel renaming is needed when the original mapping is correct.
- `--mix-vehicle` adds the built-in senders to a recording. Without it the virtual vehicle does not generate CAN frames. The parked selector pin remains driven. With `--silent` the separate pin source is also absent. Synthetic wheel taps and idle RPM require generated frames.
- A report supplies a nominal rate per channel. An explicit `--can0-rate` or `--can1-rate` overrides it. A compact log uses the configured wire rates, default 500 kbit/s. No setting changes the guest’s CAN registers.

## Which records are accepted

**Emulator CSV.** Use the exact 13-column header from `--can-report`. Rows from the vehicle, adapter or a previous recording use their start ticks relative to the original timeline. **LOG-01 deliberately excludes prior IPC output rows.** Reinjecting them would make a second run appear to produce a response before its processor had transmitted anything. The importer reports the number excluded. End ticks, results and assigned mailbox numbers are never fed to the guest. The file must have one rate per channel and at least one external input. No service or identifier allowlist exists.

**Compact candump.** Use timestamped, single-line classic frames such as these synthetic examples.

```text
(1.000000) can0 123#0102
(1.001000) can1 00000025#03
(1.002000) can1 321#R4
```

Times use 1–9 decimal places. The first timestamp sets zero for both channels. Each relative time is rounded to the nearest reference tick. Supported interfaces are can0, can1, vcan0 and vcan1. Three hex digits select a standard identifier. Eight digits select an extended identifier. Empty payloads and RTR with optional length 0–8 are supported. See [can-utils frame syntax](https://github.com/linux-can/can-utils/blob/master/lib.h). This is a subset. FD, error frames, enhanced DLC suffixes, annotated output, missing timestamps and multi-line formats are unsupported.

A compact capture has **no sender provenance**. Every supplied frame is external, including a frame originally sent by an IPC if present. For an output comparison, prepare an external-only capture with known senders. A log alone cannot reconstruct analog voltages, elapsed time before recording, discrete wiring or the exact original start state. Many capture tools timestamp receipt. Treating those timestamps as release times is a model assumption.

Both readers require UTF-8 and nondecreasing times on each wire. Empty lines and lines starting with # are ignored. Invalid records give a line number. The file is parsed into memory once. Each wire has an independent cursor. Recordings can include private vehicle data. Keep them outside Git.

## Reuse and verification

Use `can::Recording::parse(reader, tick_hz)`. Call `Machine::set_recording` at the intended start boundary, or attach `recording.playback(channel, origin)` to a bare `can::Wire`. The caller of the bare wire must include `next_release()` among its scheduling deadlines when idle. The board already does this. A frame becomes a contender at its recorded time. Intermission and arbitration can push actual transmission later. The released count is the number offered for arbitration. It is independent of the guest’s RX count. A checkpoint preserves cursors and queued frames. A board reset neither rewinds the recording nor restarts external traffic.

The [parser](../packages/can/src/recording/parse.rs), [format and scheduling tests](../packages/can/tests/recording.rs) and [controller tests](../packages/mpc5606s/tests/recorded.rs) are independent of vehicle firmware.

Five development cases were recorded and played to their original instruction budgets. The first menu, Gauge Detail, Track Apps, Driver Assist and application-only VBF runs all reproduced the original final BMP, complete CAN report and PWM report byte for byte. In the first menu case 2,736 external releases reproduced all 221 guest transmissions. The EEPROM contents and timing report also agreed. Repeating without the discrete selector source changed 29 of 221 output identifier/data pairs despite identical LCD pixels. The match demonstrates repeatability within the model. No physical recording was available.

A separate Mac worker test armed recording before ignition. The paused snapshot, closed file and writer each counted 3,560 rows. Feeding the 3,289 external rows to the CLI with the same machine setup reproduced all 271 outgoing frames and the full CSV. Counts in a live run vary with the host's stopping time.
