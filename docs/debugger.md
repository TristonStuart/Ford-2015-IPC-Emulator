# Processor debugger

The [debugger package](../packages/debugger/src/stops.rs) handles host stop conditions and a ring of attempted instruction positions. The CPU and peripherals accept no breakpoints. Their behavior is independent of labels, firmware filenames and the GUI. The [bench](../full_emulator/src/bench.rs) returns control at the requested boundary.

## Desktop

Open **View → Processor** with ⌘B. Choose an event or enter a hex instruction address. Select **Arm once**. You can do this before power on to stop at the reset vector or during boot. If already paused, choose **Resume** after arming. Step executes one slot. The processor view shows all general registers and the implemented exception and control registers. CHKPC is a host observation of the last checkstop PC. WAIT reports a held bus read. Dashes denote unavailable data. PVR and SVR are [explicit identity inputs](processor.md#register-access-and-identity).

Enable **History** to keep 48 recent positions. The newest attempt appears first. Hover a row to see the number of instructions retired before it. Turning off history removes the stored positions. The checkpoint includes active conditions, a pending stop, history and the board. Restore pauses the Mac session. A serial client remains external.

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

## Embedding

Use `bench.debug.arm(Some(debugger::Target::Scan))`, optionally `bench.debug.set_depth(48)`, then `bench.run_ms(100)`. Check for `Progress::Stopped` and inspect `bench.debug.hit()`, `bench.debug.history()` and `bench.machine.regs()`. A subsequent positive budget resumes. The [replay tests](../full_emulator/tests/replay.rs) compare stepped and continuous execution. The [desktop panel](../full_emulator/macos/Processor.swift) is a separate consumer of the session state.
