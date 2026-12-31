# Virtual Microwire EEPROM

The [chip model](../packages/ipc_core/src/fr33/eeprom.rs) contains 1,024 sixteen-bit words, in physical polarity. The [board](../packages/ipc_core/src/fr33/mod.rs) connects select, clock, data-in and data-out to the assumed SIUL pins. Firmware clocks commands onto these pins. Loading a file initializes the chip only. There is no patch to application memory.

## Optional example

[The synthetic GT example](../example_assets/2015_mustang_gt/README.md) is an explicit input. Select **GT example** in Firmware Profile or pass `--eeprom-example gt` instead of a file. It follows the same logical import path as a user dump. The virtual chip receives no runtime overrides. Given the same input sequence, loading the standalone file and the embedded copy produced identical LCD images, virtual CAN logs and committed logical snapshots for both reference pairs.

## Save and reuse a run

On the Mac, start a session, then choose **File → Save Virtual EEPROM (Logical)** or **File → Save Virtual EEPROM (Physical)**. Choose a new destination. To reproduce a specific point, pause the machine or [arm a stop](debugger.md) before saving. Select the corresponding polarity when reloading in Firmware Profile. The saved file can contain personal vehicle data.

From the CLI, give output files new names. These commands use the provisional [Unused slots](board_profiles.md) profile.

```sh
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical original.bin --assume-unused-writes --until-screen --eeprom-report activity.csv --save-logical after.bin --save-physical chip.bin

cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-physical chip.bin --assume-unused-writes --until-screen
```

Both snapshots contain exactly 2,048 bytes. Logical polarity complements each physical byte once. The chip copy excludes uncommitted changes and preserves the last completed words. It contains no command shifter, pending write, processor, RAM or peripheral state. Use a live checkpoint to continue a partially completed operation. The emulator never writes back to an input automatically. The output writer creates files exclusively.

The local session can return a copy explicitly using `chip logical` or `chip physical` followed by `run 0`. A file path is never sent to the core. See [packet framing](session.md). Only the simulated chip is available through this mechanism.

## Observe pin-level activity

`--eeprom-report` enables an ordered CSV. Each row has a reference tick, operation, phase, word index when applicable and changed word count. A read records the word load, including a sequential load after wrapping at the end of the chip. Values are omitted. The index is zero-based in words. The changed count is meaningful at commit.

| Phase | Meaning |
| --- | --- |
| Read | A word entered the outgoing shift register. |
| Latch | The write-enable latch changed or was set again. |
| Disabled | The host observed a complete write or erase command while writes were disabled. |
| Start | Chip select fell after a complete, enabled write or erase. |
| Commit | The assumed internal cycle elapsed. The operation count increases even if no stored word changed. |

For library use, enable `machine.trace_eeprom(true)`. Read `machine.board().eeprom().transactions()` or use `machine.drain_eeprom()` periodically to limit retained history. An untraced run stores no event log. `Eeprom::snapshot` is a passive copy of committed contents. `Eeprom::busy_until` reports the current deadline. The trace and observation controls never change pin state.

## Timing experiment

EEPROM-01 assumes a two-millisecond write or erase cycle. Use `--eeprom-cycle-us N` to vary it. Zero completes on deselection. One duration applies to single-word and whole-array operations. An already scheduled operation retains its original deadline. A controller reset leaves chip power applied. A complete machine restart reads the selected input again. This does not model wear, torn writes or removal of chip power.

The AJ/RH run at `62954e2` with the supplied logical image and Unused slots reached the same first menu at each setting below. All four made 715 reads. This table predates the additional ABS traffic.

| Cycle | Completed writes | Busy at capture | Changed words from input |
| ---: | ---: | --- | ---: |
| 0 µs | 3 | No | 1 |
| 2,000 µs | 3 | No | 1 |
| 5,000 µs | 2 | Yes | 0 |
| 10,000 µs | 2 | Yes | 0 |

At 2,000 µs the first two writes repeated existing values. The third started at tick 199,908,812 and completed at 200,036,812. Loading the resulting physical snapshot in a new machine produced the same first BMP. This does not measure the real chip's timing or validate the semantics of individual stored values.

With [generated road and brake inputs](driving.md) and I²C1 open, a new run at the same four durations again made 715 reads and produced identical first-screen BMPs. This time each run completed two writes, had no pending operation and changed no stored word by that scan. The 2 ms case committed at ticks 21,480,892 and 22,133,788. Even a modest change in external traffic can change when guest storage activity appears.

A comparison using the LED drivers found a further input-dependent difference. At 8.7 modeled seconds the reference Gauge Color screen matched between `62954e2`, `c46c67d` and `7c9ad81`. The physical-polarity EEPROM copy on the latter two differed from the first at offsets 2000, 2001 and 2003. Replaying each older vehicle trace on the latest engine reproduced its corresponding chip and LCD. On the latest timeline, removing the added `0x108` frames alone or restoring only the old `0x076` payloads retained the latest result. Reverting both inputs reproduced the older contents. This is why regression records should include the vehicle trace alongside the initial images. The purpose of those bytes on the actual cluster is unknown.

In a separate LED-pair run at `62954e2`, the car traveled at about 60 mph for 84 virtual seconds, parked and shut down through the ordinary ignition path. The distance increased continuously across the 0.6 mile point. After the firmware reached standby, the LCD footer on wake matched the parked value. A cold boot in a new process with a copy of the guest-written chip reproduced the parked Gauge Detail frame byte for byte. The image on disk was untouched. This is an observation of firmware behavior, with no host counter painted over the display.

See the [synthetic pin tests](../packages/ipc_core/tests/eeprom.rs) for enable, disable, wrapping reads, pending work, full-array operations and snapshot behavior.
