# Processor debugger

The [debugger package](../packages/debugger/src/stops.rs) handles host stop conditions and a ring of attempted instruction positions. The CPU and peripherals accept no breakpoints. Their behavior is independent of labels, firmware filenames and the GUI. The [bench](../full_emulator/src/bench.rs) returns control at the requested boundary.

## Desktop

Open **View → Processor** with ⌘B. Choose an event or enter a hex instruction address. Select **Arm once**. You can do this before power on to stop at the reset vector or during boot. If already paused, choose **Resume** after arming. Step executes one slot. The processor view shows all general registers and the implemented exception and control registers. CHKPC is a host observation of the last checkstop PC. WAIT reports a held bus read. Dashes denote unavailable data. PVR and SVR are [explicit identity inputs](processor.md#register-access-and-identity).

Enable **PC history** to keep 48 recent positions. The newest attempt appears first. Hover a row to see the number of instructions retired before it. Turning off history removes the stored positions. The checkpoint includes active conditions, a pending stop, history and the board. Restore pauses the Mac session. A serial client remains external.

| Target | Boundary |
| --- | --- |
| Hex address, e.g. `0x18` | Before the next instruction at this PC. The address must be even. |
| `bus-off@0` or `bus-off@1` | At the first boundary after [bus-off entry](can.md#bus-off-and-recovery) on that wire. Re-arming while off waits for another entry. |
| `standby` | The first completed [STANDBY entry](power.md). A slot budget cannot advance a stopped processor. Resume elapsed time for wake events. |
| `reset` | After a guest reset, including a modeled checkstop reset. A host-requested reset has its own command. |
| `exception` | After delivery into a modeled exception vector, including a [program interrupt or system call](architecture.md#program-exceptions-and-system-calls). A model gap is a separate error. |
| `irq` or `irq@184` | After acceptance of any interrupt or a selected decimal interrupt vector, before execution of its handler. |
| `scan` | After a controller scan including delivery of display output. An empty frame can trigger this event. |

One pending condition is supported. A hit disarms it. Arming another replaces it. If an interrupt changes the PC during an instruction boundary, the observed next address is the vector. The trace never installs a trap instruction.

## Reproduce with the portable host

The included fixture needs no vehicle files. At the first stop below, four instructions have retired. The second example records the first scan even if no layer qualifies for the populated-frame check.

```sh
cargo run --release -- --break 0x18 --history 4
cargo run --release -- --break scan --history 8
```

Here are two optional examples with local inputs. The first uses strict coverage. The second uses [the explicit unused-slot experiment](board_profiles.md).

```sh
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --break reset --history 8
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --break irq@184
```

In the local AJ/RH experiment the first guest reset entered PC `0x00000008` after 635,791 retirements, at reference tick 3,463,904. The last attempted PC was `0x000884EE`. The instruction did not retire. At the display interrupt the next PC was `0x0000CAE0`, the current software vector. The interrupt handler label in the AJ trace occurs later. These observations depend on this board model and the selected images.

The CLI prints recent attempts in chronological order. The [session protocol](session.md) accepts 0–4096 positions per reply. That bound is a transport decision, recorded under DBG-01 in [the ledger](restrictions.md). The debugger package and standalone CLI use the requested depth without a fixed history cap. A large history costs memory and execution time. A target that the run did not reach produces an inconclusive CLI result. A successful break reports the selected boundary only.

## Device registers

Use **Devices** to compare the state at two stops. **Pin values** holds a copy from every group, so switching groups preserves the same reference. **Save CSV** records name, address, bit width and decimal values with the current and pinned PC and reference tick. Clock gates are derived signals and have a blank address in the CSV. Empty values indicate unavailable observations. **Events** records recent transitions. Two device snapshots alone cannot show everything that happened between them.

| Group | Useful for |
| --- | --- |
| Reset | RGM reset flags, mode entry, wake and interrupt state |
| eMIOS | Module clocks, global flags and channel disables on each bank |
| PIT | Timer lengths, current counts, control bits and expiration flags |
| CAN | The two controller clocks, counters, flags, masks and free-running timers |
| ADC | Active sampling phase, triggers, completion and threshold controls |
| Inputs | Raw result registers and ADC codes interpreted with the current alignment setting |

The [device list](../full_emulator/src/session/devices.rs) reads the passive board view. No observation acknowledges an interrupt, clears ADC validity, unlocks a mailbox, delivers a frame or runs a CPU instruction. A register's passive storage can differ from what a side-effecting read would return. The ADC detail column can also differ from the original sample if the program has changed alignment since conversion. A cleared valid bit alone cannot distinguish an old result from an unused channel.

### Compare one strict reset

Use the reference AJ/RH files with PBL reset and Strict. This observation is specific to that pair. Before power-on, choose **Program counter**, enter `884ee` and click **Arm once**. Power on and wait for the stop. In **Devices** choose **Pin values**. Select **Guest reset**, arm it and click **Step**. On the reference run, PC moved from `0x000884EE` to `0x00000008`. RGM_FES gained bit `0x0008`. The peripheral gates at the issuing instruction had already opened. The new board state closed them. The [first-reset script](../example_assets/scenarios/first-reset.ipc) checks these values from the [same protocol](session.md#device-snapshots). See the [model uncertainty](emios.md#reproduce-the-failing-store) before interpreting the result.

## Event history

Choose **Processor → Events**. This view keeps the most recent 64 transitions. It works independently of PC history. The latest event appears first. Hover over a row to see when the host observed it and how many instructions had retired. **Save CSV** writes a copy in chronological order to a new file.

The CLI defaults to no recorder. Use `--events 64` to print the latest 64 observations, or `--event-report events.csv` for a file with a default depth of 256. Combine the two for a different depth. These are snapshots of the retained window. Read the dropped count or first sequence number before interpreting an incomplete timeline.

```sh
cargo run --release --locked --offline -- --events 32 --event-report bars.csv
cargo run --release --locked --offline -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --break reset --events 32 --event-report reset.csv
```

| Column | Meaning |
| --- | --- |
| `sequence` | Sequence number within the current observer branch. Restoring a checkpoint rewinds the branch. |
| `event_tick` | Device or reset timestamp when available. For sampled changes, this is the observation tick. |
| `observation_tick` | The 64 MHz reference time when the bench recorded the observation. |
| `pc` and `retired` | Processor position at that boundary, possibly already at a new reset entry or handler. |
| `kind` and `reason` | Source and change. The desktop expands some names for readability. |
| `value` | Decimal address, vector, clock frequency, wake mask, scan number or register identifier when applicable. |
| `instruction_pc` | Issuing instruction address for a fault, when known. |

In the strict AJ case the write at `0x000884EE` targeted `0xC3FA0020`. Both the checkstop and reset were observed at tick 3,463,904. The reported boundary PC was already `0x00000008`. In the [bus-off case](can.md#bus-off-and-recovery), hardware state changed during an instruction. The controller tick therefore preceded the observation tick. The PC at observation is not a claim that the corresponding instruction caused the bus fault.

[EVT-01](restrictions.md) describes the observer’s coverage. The [event adapter](../full_emulator/src/events.rs) samples clock and power transitions, checkstops, resets, guest exceptions, flash phases, changes in scanout state, bus-off and recovery, and model stops. It can miss a short-lived state that begins and ends between observations. LCD **Populated** uses the same foreground threshold as the screen stop. For individual interrupts, frames, MMIO or instruction attempts use their separate observers. The timeline records the current branch only. A restore removes future observations instead of appending a second branch.

For another host, call `bench.set_event_depth(100)` and iterate `bench.event_history().unwrap().rows()`. The [generic timeline](../packages/debugger/src/timeline.rs) takes any caller-owned payload and has no dependency on the board, session or desktop.

## Embedding

Use `bench.debug.arm(Some(debugger::Target::Scan))`, optionally `bench.debug.set_depth(48)`, then `bench.run_ms(100)`. Check for `Progress::Stopped` and inspect `bench.debug.hit()`, `bench.debug.history()` and `bench.machine.regs()`. A subsequent positive budget resumes. The [replay tests](../full_emulator/tests/replay.rs) compare stepped and continuous execution. The [desktop panel](../full_emulator/macos/Processor.swift) is a separate consumer of the session state.
