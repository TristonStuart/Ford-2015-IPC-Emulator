# Driving the Rust bench from another host

For a human-readable command file with named comparisons and no binary reply parsing, use [scenarios](scenarios.md). A Rust host can also call the [typed API](../full_emulator/examples/embedded_session.rs) directly.

Start `target/release/full_emulator --session` with the normal image, boot-mode and coverage options. With no files it uses the synthetic test. Send one ASCII command per LF-terminated line to stdin. The worker writes packets only for `run` and `step`. Send either command last in a batch and read the complete response before sending the next batch. Input errors are reported on stderr and end the worker. A model stop is sent as part of the response and inspection remains available.

The host controls elapsed time. There is no wall-clock sleep in session mode. Requests that need no elapsed time can end with `run 0`.

With `--boot-status` each reply adds `workerVersion`, `bootTicks` (64 MHz ticks since reset), `appExecuted` (an instruction in application flash retired since reset), and `lcdPopulated` (the current captured display has a layer and at least 1% foreground pixels). A model stop can add `faultKind` and `faultAddress`. Checkpoint restore restores the entry observation. Reset clears it. The Mac opts in. Initial observation can cost host time during a long loader-only run. For per-region totals use `--trace-regions`. See [BOOT-01](restrictions.md#host-and-input-rules).

| Command | Effect |
| --- | --- |
| `run 20` | Advance by 20 virtual milliseconds, splitting input updates at millisecond boundaries. |
| `step 1` | Attempt one instruction. A synchronous exception or reset need not retire it. In standby, use `run` to advance external time. |
| `tap down`, `hold ok`, `release` | Queue one timed tap, set a sustained key, or release. Supported names are up, down, left, right, ok. |
| `set rpm 800` | Update one vehicle input. See units below. |
| `analog 36 600` | Drive a [converter input](sensors.md#conversion-order-and-timing) in raw 10-bit codes. Accepts 32–41, 43–48 and 64–71. |
| `mycolor on`, `mycolor off` | Include or omit the [latest successful lighting request](#mycolor-requests). No hardware configuration changes. |
| `devices on`, `devices off` | Add or remove [passive device fields](#device-snapshots) on subsequent replies. Off by default. |
| `events 64`, `events 0` | Set retained system event depth. Zero releases the timeline. Re-enabling starts at the current machine boundary. See [event history](debugger.md#event-history). |
| `break 0x18`, `break reset`, `break off` | Arm a [one-shot stop](debugger.md) or clear it. Also accepts `exception`, `irq`, `irq@N`, `bus-off@0`, `bus-off@1`, `standby` and `scan`. |
| `history 48` | Keep the last 48 attempted instruction positions. Zero disables history. Maximum 4096 in this protocol. |
| `csv` | Append the complete CSV for this slice, including its column header, to the next reply. |
| `set head 85`, `set oil 90`, `set trans 55` | Independent PCM temperatures in °C, −60 through 195. Use `auto` instead of a number to resume following coolant. |
| `set boost -600` | Relative manifold pressure in tenths of kPa. The encoded interval is −2068 through 6123. |
| `set oilLow 1`, `set idleStatus 1` | Low-pressure switch (0/1) and PCM idle notice (0 clear, 1 countdown, 2 shut off). |
| `set panelMode auto` | Follow the parking lights. `day` and `night` force a range. `raw` returns to the last raw byte. |
| `set dayLevel 6`, `set nightLevel 12` | Set independent brightness levels 1–6 and 1–12. Only the selected range goes on the wire. |
| `set dimmer 12` | Select raw mode and supply an explicit byte, 0–255. Use 13–18 for day. Zero can retain the previous drive. |
| `set holdDimmer 1` | Hold the requested level when the key and parking lights are off. Set to zero for the usual key-off behavior. |
| `chip dflash` | Request the 64 KiB committed internal data flash once. Use `run 0` for the current boundary. This shares the chip payload slot with EEPROM export. |
| `chip logical`, `chip physical` | Request the committed virtual EEPROM once, from the boundary of the next reply. Follow with `run 0` for an immediate copy. |
| `ack 1 0`, `ack 1 1` | Suppress or restore peer acknowledgement of controller transmissions on virtual CAN1. Select 0 for CAN0. |
| `tx-fault 1 1`, `tx-fault 1 0` | Turn the optional local transmit readback fault on or off. Each virtual controller has its own setting, retained across guest resets. |
| `ramp 10461 5800 6500` | Change road speed (hundredths of km/h) and RPM linearly over a positive duration in ms. Requires virtual ignition on. |
| `ramp 0 850 4000 brake`, `ramp stop` | Apply the pedal during a ramp. Stop holds current RPM and speed and restores temporary controls. |
| `set ground 9750`, `set ground auto` | Independent ground-speed estimate or follow road speed. |
| `set speedStatus 0`, `set pedalStatus 0` | Change the assumed incoming status bits independently of the values. Restore each with 1. |
| `send 0 s 123 010203` | Queue a sample on CAN0. Use 0 or 1, s or x for standard or extended, hex identifier, and zero to eight hex bytes. Use - for no bytes or R0 through R8 for a remote frame. |
| `save`, `restore` | Replace or restore one in-memory checkpoint. Explicit restore resends the LCD. |
| `reset`, `lcd`, `quit` | Functional reset, force the next response to include available pixels, or terminate. |

Signal units are integers. `speed` is hundredths of km/h, `rpm` is revolutions per minute, `coolant` and `intake` are °C. `afr` and `consumption` are tenths of AFR and L/100 km. `lat` and `lon` use hundredths of g. `lf rf lr rr` use kPa. `turn` is 0 off, 1 left, 2 right, 3 hazard. `selector` uses −1 for automatic or 0–4 for P R N D S.

Switches take 0 or 1. Module presence uses `pcm bcm abs rcm sccm`. Other switches are `ignition belt hood driver passenger parking high fog brake parkbrake pedal airbag absfault slip stability mil readiness charging`. The sender implementation lives in [vehicle](../packages/vehicle/src/lib.rs).

## Reading a packet

1. Read four bytes as a big-endian unsigned length N. Read exactly N bytes of UTF-8 metadata.
2. The first line starts with `IPC1`. Each subsequent space-separated field on that line is `key=value`. Treat unknown fields as optional. Further lines are CAN records or an error line starting with `!`.
3. Read exactly `pixels` bytes after the header. When present they are row-major RGBA8, top left first. If `pixels` is zero with nonzero dimensions, keep your previous frame. If dimensions are zero clear it. Never infer that a blank display implies an execution failure.
4. Only after a chip request, read exactly `chipBytes` additional bytes after the pixels. Read 2048 bytes for `Logical` or `Physical`, or 65536 bytes for `DataFlash`. Check `chipFormat` and `chipBytes` together. This optional payload appears once and is never replayed by a checkpoint.
5. Only after a `csv` request, read `csvBytes` bytes of UTF-8 after the pixels and any chip bytes. This includes the header line and `csvRows` timed events. To join batches, write the first complete CSV and skip the header on subsequent batches. This option is one-shot and independent of the visible CAN list.

When started with `--session --can-report PATH`, the CLI writes one report of completed attempts across replies, flushing after each slice. CLI snapshots requested by `--frame`, `--save-logical`, `--save-physical`, `--save-dflash`, `--eeprom-report`, `--pwm-report` and `--mmio-report` are written from the last state on clean quit or EOF. The client remains responsible for reading the reply stream. A restore can move the board clock backward, so for a replayable recording start a separate output when restoring. The desktop closes a recording before it restores.

[Drive](driving.md) reports `road`, `ground` and `rpm`. The first two use hundredths of km/h. `groundAuto`, `speedStatus` and `pedalStatus` describe ABS inputs. `lat` and `lon` use hundredths of a g. A segment reports `rampLeft` and `rampMs` in virtual milliseconds and its endpoints as `rampTo` and `rampRpm`. `rampBrake` is the segment request, `pedal` is the current switch. The five ramp fields return to zero on completion or hold.

When enabled, `eventDepth`, `eventTotal` and `eventDropped` describe the retained window. `eventLog` contains the current entries oldest first, separated by commas. Each row is `sequence@event_tick@observation_tick@pc@retired@kind@reason@value@instruction_pc`. Numbers in the session are decimal. A dash marks an unavailable value or instruction. The desktop defaults to 64 events. CLI sessions and scripts allow 0 through 256 to bound the header. The standalone debugger accepts any caller-selected depth. Reading a header never drains the timeline. A checkpoint restores it. [EVT-01](restrictions.md) describes sampling limits.

The [data flash](data_flash.md) reports `dflashPhase`, `dflashDue` (zero without a scheduled deadline) and `dflashChanged` (latest changed tick, absent until a change). `dflashPrograms` and `dflashErases` count processed double words and writable erased sectors. Check `dflashProtected`, `dflashFailures`, `dflashInterrupted`, `dflashSuspends`, `dflashWaits`, `dflashBlocked` and `dflashUnknown` for exceptions to ordinary completion. `busHeld` and `busWaitTicks` show a held CPU read and cumulative reference ticks spent waiting. Inspect the phase even if the deadline is zero. Staged and suspended operations have no deadline.

[Code arrays](code_flash.md) use the same phase, deadline and activity suffixes with `cflash0` and `cflash1` prefixes. For example `cflash1Waits` counts held reads against the upper code bank and `cflash0Interrupted` counts aborts and resets that interrupted the lower bank. `busWaitTicks` includes instruction fetches and data reads. Code arrays have no `chip` payload. Use a checkpoint to keep all three controllers and the CPU synchronized.

`chipDue` is the write or erase deadline in reference ticks, or zero if idle. `chipCycleUs` gives the timing assumption in microseconds. A snapshot contains only committed contents. See [EEPROM timing](eeprom.md).

When `armed` is present its value names the pending condition. When `stopped` is present execution returned early. A positive run or step resumes. A zero-length query leaves the stop in place. A manual host reset clears an old hit and preserves a pending condition. CPU fields include `r0` through `r31`, `ctr`, `cr`, `xer`, `ivpr`, `srr0`, `srr1`, `csrr0`, `csrr1`, `dear`, `esr` and `mcsr` as decimal values. The last exception supplies `exception`, `exceptionPC` and `exceptionVector`. Only exceptions associated with a bus or operand address supply `exceptionAddress`. `history` is the depth. `recent` contains comma-separated `HEXPC@tick@retired` samples, oldest first. A failed instruction attempt can leave the retirement count unchanged.

[QuadSPI](quadspi.md) activity appears as `qspiCommands`, `qspiDone`, `qspiBytes`, `qspiBuffered` and `qspiPending`. `qspiCpu` and `qspiDma` count words removed by flag writes and DMA. `qspiOverflow` and `qspiInterrupted` are separate from successful completion. `qspiOpcode` is absent until the first accepted instruction.

For the [external graphics array](quadspi.md#external-array-and-write-timing), `norPhase` identifies the pulse, `norDue` gives its absolute deadline or zero, and `norStatus` contains the BUSY and WEL bits. `norPrograms`, `norErases` and `norIgnored` count completed and ignored chip commands. `norChanges` counts changed bytes over time. `norChanged` is the last change tick, if any. `qspiTxBytes` is FIFO occupancy. `qspiUnderruns`, `qspiRejected` and `qspiBusyReads` identify starvation, rejected words and overlapping reads. Command completion and chip completion are separate.

With Board timing the [graphics bus](quadspi.md#memory-mapped-bursts) reports `gfxBursts`, `gfxDone`, `gfxReplaced`, `gfxWords` and `gfxHits`. `gfxReady` and `gfxPending` count bytes in the current burst. `gfxCpuReads`, `gfxCpuWaits`, `gfxCpuTicks` and the corresponding `gfxDma` fields split completed reads, held requests and elapsed reference ticks by master. `busClockStopped` identifies a CPU read waiting on an unclocked peripheral without a scheduled clock transition. A time budget can advance external devices in this state.

The `region` label describes the current PC. `dflashReads` and `graphicsReads` report successful CPU and DMA reads. With `--trace-regions`, `attemptsN`, `retiredN` and `entriesN` are cumulative. Indices 0 through 4 denote PBL, application, SRAM, other addresses and the MCU boot window in that order. See [boot cases](boot_cases.md).

The `timing` field names the [selected timing policy](timing.md). For the two estimates, `issue`, `stalls`, `splits`, `flashWait`, `bridgeWait`, `flashHits` and `flashMisses` are cumulative. Stalls and splits are included in issue cycles. The extra wait fields are zero for the core-only estimate.

The four decimal [clock policy masks](clocks.md) are reported as `ps0` through `ps3`. A set bit describes a selected running policy. A missing upstream source can still prevent timing progress.

For a [CAN recording](recordings.md), `loggedN` and `releasedN` give total external inputs and the number released to arbitration for each wire. `logExcluded` counts previous IPC rows. `simVehicle` and `simCAN` report the external vehicle model and its generated frames separately. A timeline and its cursors survive cloning.

For each wire N (0 or 1), `ackN` is the current peer setting. `ackErrN` counts actual missed acknowledgements, `tecN` is the current transmit error counter and `lostN` counts FIFO overflows. These fields are passive. See [missing acknowledgements](can.md#test-a-missing-acknowledgement).

During [bus-off](can.md#bus-off-and-recovery), `busOffN` is 1, `manualOffN` indicates pending manual release and `idleGroupsN` shows completed idle groups. During this interval the TX counter reports group progress. `recN` shows the receiver counter. `txFaultN` is the local feedback switch.

The host keeps `bitErrN` and `offCountN` across guest resets. The totals `recoveriesN`, `offResetsN` and `offMcuResetsN` distinguish a completed idle sequence from a FlexCAN soft reset or a whole-board reset while off. `offTickN` and `offExitN` are the latest entry and exit ticks, absent until observed. A stop can precede the error delimiter, so fewer failed attempts may have reached the CSV than the number of detected bit errors. Checkpoints include the pending attempt and all observer totals.

The `scans` counter advances on DMA completion. `panelMilliHz` is the modeled [scan frequency](display.md) in millihertz rounded for presentation, or zero without a running raster. It is independent of host redraw rate.

The header carries reference ticks, retirements, PC, MSR, link, stack, clocks, exception and reset counters, two bus summaries, signal and chip state. Motor indices 0–3 are speed, fuel, temperature and tach. `m0` is mechanical displacement in phase units, `a0` and `b0` are signed winding duties, and `u0` counts applied vectors. Lamp bits follow [the board pin list](../packages/ipc_core/src/fr33/outputs.rs). CAN rows contain end tick, channel, sender, hex ID, format, DLC, data, result and mailbox (−1 if none). Packets drain the observer log. Use short slices for interactive sessions to bound host memory and latency.

See [the encoder](../full_emulator/src/session/packet.rs) and [the session regression tests](../full_emulator/tests/session.rs). A checkpoint keeps independent device state in memory. Code and internal data flash share committed bytes until a write. The external graphics image also uses copy-on-write storage and tracks its own chip deadline. Checkpoints include controller phases, pending writes and scheduled deadlines.

### Adapter bytes

Send `ft open` or `ft open 1` for the standard FR33 harness with pins 3/11 on CAN1. Use `ft open 0` to route that pair to CAN0. Both choices keep pins 6/14 on CAN1. Use `ft HEX` to supply a chunk of serial bytes, and `ft close` to detach it. Follow with a run or step command. A metadata line beginning with a colon carries hexadecimal response bytes. `ft`, `ftPins`, `ftHz`, `ftBus` and `ftMiss` give mode, connector pair, configured bit rate, selected wire and cumulative mismatch count. A restored checkpoint has no active serial adapter. See [the serial guide](adapter.md).

### Sensor inputs

The [sensor guide](sensors.md) separates board ADC readings from CAN messages. `headC`, `oilC`, `transC`, `boost`, `oilLow` and `idleStatus` are effective virtual sender settings whenever that vehicle exists. They do not indicate that a message was accepted or displayed. `analog 36 600` restores the default supply code. Fuel channels 33 and 34 each start at 300.

### MyColor requests

The desktop subscribes when it opens the worker. Text clients can send `mycolor on` followed by `run 0`. The subscription defaults to off and is independent of checkpoints. The last observed request is included in a checkpoint. No fields are sent before a qualifying IPC transmission or after a reset or standby until a new request arrives.

`colorTick` is the CAN transfer end in reference ticks. `ambientLow` is one for Low. `ambientColor` and `gaugeColor` use 0 for off, 1–7 for Ice Blue, White, Green, Purple, Blue, Orange and Red, 8 for custom, and 255 for an unknown setting. Only custom requests include `ambientR`, `ambientG` and `ambientB` or their `gauge` counterparts, each 1–5. These are selected settings. Use `red0` through `white1` from the [actual drivers](lighting.md#trace-the-signal) to draw the dial markings. They can change independently of the setting, including a tachometer warning.

### Device snapshots

Send `devices on` followed by `run 0`. Each later reply carries `deviceMap` and named decimal values until `devices off`. This is a host subscription, independent of checkpoint save and restore. The Mac app subscribes while the Processor sheet is open.

Each comma-separated descriptor is `group@name@address@bits`. Address and bit width are decimal. The name is also a header key. For example, `RGM_FES` is a 16-bit status value. `GATE_EMIOS0` is a one-bit effective clock enable with address zero to indicate a derived signal. An absent key means the observation is unavailable. [The table](../full_emulator/src/session/devices.rs) is the source of names. Device values can be used in scenarios, for example

```text
devices on
run 0
capture previous
step 1
expect RGM_DES == @previous
devices off
```

The [desktop guide](debugger.md#device-registers) describes the six groups, pinning and the difference between a snapshot and a bus read.

### CPU identity and register snapshot

Fields `pid`, `pir`, `hid0`, `hid1`, `bucsr`, `sprg0`, `sprg1`, `dsrr0` and `dsrr1` use decimal values in the header. Optional `pvr` and `svr` are omitted until specified. The [processor panel](processor.md#register-access-and-identity) displays hexadecimal. `busHeld` denotes an outstanding CPU read. All are observations.

### External module power

With a vehicle, `dimmer` reports the active code before power conditioning and `panelRequest` reports the selected outgoing byte. Under `mycolor on`, `panelMode`, `dayLevel` and `nightLevel` expose the input settings. `panelCode` is the latest observed CAN1 byte, including during playback, and is absent until a matching delivery. See [lighting](lighting.md#day-and-night). With `--led-pair`, `ledGroup0` and `ledGroup1` are the two group registers. `red0`, `green0`, `blue0` and `white0` are the first dial's live drives, with the same keys ending in 1 for the second dial. The scale is 0–65535. See [lighting](lighting.md).

See the [power experiment](power.md) for a runnable sequence. `standby` is the current halted state, `sleeps` counts accepted entries and `wkpu` is current WISR. `sleepTick` appears after entry. `wakeTick` and `wakeFlags` capture the latest wake before restarted firmware clears the source. These ticks are on the 64 MHz reference timeline. `reset=StandbyWake` distinguishes this path from a software or watchdog reset. An inactive panel returns width, height and pixel length zero. Clear the displayed image when that happens.

`set quietAfter 10000` sets the post-ignition transmission interval in milliseconds. Use `0` for immediate silence or `-1` to keep sending. The CLI equivalent is `--quiet-after-ms N` or `--quiet-after-ms never`. With the vehicle attached, `quietAfter` reports the selected delay and `busQuiet` reports its current timer state. Scheduled modules alone obey this timer. An external recording or another sender may keep the wires busy even when `busQuiet=1`. See [VEH-04](restrictions.md) for the assumptions.
