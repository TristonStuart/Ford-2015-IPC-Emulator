# Execution model

```text
Mac app → binary session pipe    Text scenarios or Rust caller → Session::submit
full_emulator
  bench ── vehicle (scheduled PCM, BCM, ABS, SCCM, RCM inputs)
    │   └─ debugger (passive CPU observations)
    │
    └─ ipc_core::Machine
          ├─ e200::Processor ↔ fr33::Board through e200::Bus
          │                   ├─ program, SRAM, internal data flash
          │                   ├─ QuadSPI ↔ serial_nor (external graphics)
          │                   ├─ serial pins ↔ external EEPROM
          │                   ├─ auxiliary clocks → eMIOS → SIUL and SGL
          │                   └─ mpc5606s::Peripherals ↔ can::Frame
          └─ display::Scanout → compositor → RGBA → host
```

### Command-line entry points

[main.rs](../full_emulator/src/main.rs) converts a process result to an exit code. [cli.rs](../full_emulator/src/cli.rs) selects a batch run, a check, a session or a scenario. The same application can embed [Bench](../full_emulator/src/bench.rs) or [Session](../full_emulator/src/session/mod.rs) without importing any command-line code.

| Change | Start here |
| --- | --- |
| Add an option | [arguments.rs](../full_emulator/src/cli/arguments.rs) parses switches and native paths. Update [help.txt](../full_emulator/src/cli/help.txt) and [CLI tests](../full_emulator/tests/cli.rs). Put combinations and default policy in `Options::validate`. |
| Load a new container | [load.rs](../full_emulator/src/load.rs) reads a local file. Pure byte decoders belong in [images](../packages/images/src/lib.rs). Update [input reports](../full_emulator/src/inputs.rs) if the user needs to distinguish a new source. |
| Attach a peripheral or vehicle module | [setup.rs](../full_emulator/src/cli/setup.rs) maps launch options onto public board and bus interfaces. The devices own register behavior. |
| Change batch stopping and reporting | [batch.rs](../full_emulator/src/cli/batch.rs) owns the slot or time budget, optional wheel taps, observer stops, classification and final result. |
| Change a desktop or scenario request | [cli/session.rs](../full_emulator/src/cli/session.rs) owns process streams and [scenario](../full_emulator/src/scenario/mod.rs) owns text assertions. Live commands go through [Session::submit](../full_emulator/src/session/mod.rs). |
| Add an output | [files.rs](../full_emulator/src/cli/files.rs) selects reports for both modes. [output.rs](../full_emulator/src/output.rs) owns their encodings. Keep desktop standard output free of progress messages. |

Parsing and command validation finish before the host opens firmware files. An invalid combination can therefore report an argument error before a missing path. Input checking returns before opening output files or running a guest. A session streams CAN attempts to the selected writer while a batch buffers them until completion. Both preserve diagnostics through an early model stop.

### Single-instruction contract

[Machine::step](../packages/ipc_core/src/machine.rs) fetches and executes one instruction and retires it only on success. The next boundary advances the virtual clock, services due peripheral events, handles reset or accepts an enabled external interrupt, then returns a small event record. Multi-register operations may already have produced partial bus effects when a subsequent transfer faults. Discard or inspect a stopped experiment rather than blindly retrying the instruction.

The [bounded execution loop](performance.md#execution-paths) uses this same slot contract. A decode hit requires the current fetched bits and cannot suppress an access or an exception.

[Internal flash](code_flash.md) can stall an instruction fetch or data read. An attempt can report `held_read` before retirement. While the CPU waits, the next device deadline or host time limit advances the board. The CPU resumes the unfinished beat at the original PC. The [held-transfer tests](../packages/e200/tests/held.rs) count each request, including repeated waits and resets during split accesses. A mutable `Bus::fetch16` allows a pending fetch to request this wait, signal a notification or report an instruction-side transfer error. Use `Board::peek` for passive observation.

The core has no host clock. Board deadlines advance on the guest timeline. The host [bench](../full_emulator/src/bench.rs) schedules one vehicle phase per modeled millisecond and samples the display when a scan completes. Host pacing may sleep. It never skips CPU instructions. The [DMA engine](dma.md) interleaves scheduled bus beats with CPU execution. See [assumptions](restrictions.md).

### Two time units

- **Reference ticks** measure elapsed board time at `ipc_core::REFERENCE_HZ` (64 million per second). `Machine::cycles()`, event deadlines returned by `Peripherals::deadline()`, traces, EEPROM write time and host pacing use this unit. Existing callers can keep their timestamps.
- **System cycles** drive instruction cost, PIT, STM, ADC and sound duration counters. The model begins on the internal 16 MHz source in DRUN. The [mode controller](../packages/mpc5606s/src/mode_entry.rs) latches the requested mode on the second matching control write. It schedules oscillator stabilization, PLL acquisition and switching independently of firmware polling. Missing sources can keep the board waiting.
- [Clock conversion](../packages/mpc5606s/src/clocks.rs) preserves elapsed whole system cycles at each transition and carries fractional tick remainders between instructions at a fixed frequency. A timer with 100 cycles remaining still has 100 cycles to run after the switch. The corresponding reference deadline changes. Four modeled CPU cycles take 16 reference ticks at reset and four ticks at 64 MHz.
- **Auxiliary clock inputs** drive the two eMIOS banks. Keep the selected nominal parent rate and its divider as a ratio until computing deadlines. Counter matches, delayed pin changes and sound gate transitions are resolved in tick order between instructions. The processor samples interrupt eligibility after this work.
- `Bench::run_ms` advances to the first instruction boundary at or beyond the requested virtual duration. `Bench::run` counts execution attempts. Setting `--speed` changes host pacing only. The LCD retains nominal timing. FlexCAN derives its clock from peripheral set 2 or the selected external oscillator. Each virtual wire has its own bit rate.

[Peripheral clocks](clocks.md) use the latched run-mode policy. A gated device's local counter does not advance with the rest of the board. The external CAN wires and Microwire chip remain independent.

The [instruction timing profiles](timing.md) determine the cost of a slot. Using the same host duration can produce different instruction counts, data waits and interrupt timing. Compare clocks and event logs in addition to final display images.

### Physical inputs and observation

The board applies idle pin levels and analog inputs. A GPIO selector changes the level at ADC channel 37. The [converter](../packages/mpc5606s/src/adc.rs) handles sampling, result flags, [analog watchdogs](sensors.md#analog-watchdogs), chain completion and interrupts. Reading a data register from guest code consumes its validity flag. A debugger using `Board::peek` leaves it alone. Peeks include time-derived PIT, STM and eMIOS counts and never acknowledge a pending interrupt.

The [interrupt controller](../packages/mpc5606s/src/interrupts.rs) selects the highest enabled priority above the current threshold, breaking ties by vector number. In software vector mode a guest read of the acknowledge register saves the prior priority. Hardware vector mode acknowledges at entry. After end-of-interrupt a level request can be selected again if the guest has yet to clear its source. See INTC-01 in the [ledger](restrictions.md) for remaining timing limits.

### Peripheral access outcomes

`UnsupportedRegister` means a register or operation lacks an implementation and strict execution stops at the host. `TransferError` means a peripheral model asserted a bus error. Strict mode delivers the latter to the core. Compatibility counts the event and substitutes zero reads and discarded writes for absent slots. The [Unused slots experiment](board_profiles.md) is a third choice. It narrows write acknowledgement to the two disputed device families. [MMIO dispatch](../packages/mpc5606s/src/mmio.rs) owns the access policy. [The scheduler](../packages/mpc5606s/src/scheduler.rs) owns deadlines and ordering.

The [e200z0 termination path](../packages/e200/src/exceptions.rs) models precise errors following the [core interrupt table](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=84). With external exceptions enabled, a data access enters IVOR2 and an instruction fetch enters IVOR3. With EE clear and machine checks enabled, the processor saves CSRR0/1, updates MCSR and enters IVOR1. With both enables clear, the core latches [checkstop](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=94). The [reset controller](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1102) normally restarts it. The bench counts execution attempts separately from retired instructions so a recurring error cannot invalidate the host budget. Check `last_checkstop()`, `last_exception()`, `last_reset()` and the counts. A completed budget can include repeated resets.

### Program exceptions and system calls

The [e200 exception handler](../packages/e200/src/exceptions.rs) distinguishes synchronous program events from unsupported operations. `se_illegal`, a selected `tw` condition and a privileged operation attempted in problem state enter IVOR6 at offset 0x60. SRR0 points to that instruction. `se_sc` enters IVOR8 at 0x80 and SRR0 points to the following instruction. The model counts the system call as completed. Both paths preserve the original MSR in SRR1 and set an ESR syndrome. Their event records carry no invented data address.

The [core reference](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=97) gives the save rules in tables 5-12 through 5-15. The encodings are defined in the [VLE programming manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf#page=141). The host decoder still reports UnknownInstruction when coverage is missing. Only a defined software cause triggers one of these new vectors. The model is in order without speculative bytes or asynchronous store buffering. See [the program tests](../packages/e200/tests/program.rs) and CPU-05.

### Scalar and multiple transfers

The [data bus](../packages/e200/src/transfer.rs) follows the active big-endian byte lanes in [e200z0RM table 6-10 and section 6.4.1.6](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=155). An ordinary halfword or word crossing a word boundary performs two ordered transfers. `Width::Three` denotes the three contiguous active bytes on one of those transfers. The low address is always transferred first, even when the next address wraps to zero. A failing first transfer suppresses the second. A failing second write can leave its first portion in memory. Destination and update-form base registers change only on success.

A device can return `WaitState` before accepting a beat. CPU-07 retains the high instruction halfword, previously read scalar lanes or the next register and effective address of a multiple transfer, as applicable. Earlier successful writes stay committed and are not sent again. An eventual bus error still uses guest exception handling. A reset drops all unaccepted work.

Misaligned `e_lmw` and `e_stmw` instead enter the [IVOR5 alignment exception](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=96) before touching memory. The processor saves the original PC, MSR, effective address and syndrome. Alignment delivery does not require external interrupts to be enabled. A host-side missing address or unsupported MMIO operation does not generate this exception.

The bus represents the byte offset and active count, without an independent AHB size signal. A three-lane device-register access is a coverage gap under BUS-03. Normal memory supports all splits. The transfers occur within one execution slot at present. See the [ordered bus tests](../packages/e200/tests/unaligned.rs) and [board tests](../packages/ipc_core/tests/boot_paths.rs).

### Starting and resetting

- **Reset** requires a PBL. Read its initial program counter at offset 4. There is no check for a known application, no firmware hash requirement, no code patch and no automatic switch to application-only mode. A damaged vector can produce a fetch stop.
- **Application** requires the EXE and an explicit host selection. The EXE footer supplies the entry. Low program flash starts erased. Supplying a PBL with this mode is an input error.
- A controller reset returns to the configured entry. A functional reset retains the [unaffected processor registers](processor.md#reset-classes). A watchdog reset or wake from standby initializes a fresh core. Committed chip contents and a provisional area of SRAM survive. Time and total retired instruction counts continue. The last reset source is reported separately from the guest-visible reset latch.
- Ignition is an external signal. A fresh machine is the current cold-start boundary. [STANDBY and wake](power.md) follow the mode controller and WKPU. Battery power loss and other low-power modes remain open.

### Rendering

The [compositor](../packages/display/src/compositor.rs) interprets the latched DCU configuration, reads the selected image ranges and applies palette, alpha, key and priority rules. Pixel reads have no guest MMIO side effects. Layer omissions are counted. A black screen, including one that never becomes populated, is an observable result. Only the optional host capture request ends a run on display contents.

### Debugging

Core inspection exposes register state, event results, storage peeks and device counts. The independent [debugger](../packages/debugger/src/lib.rs) receives immutable registers for first visits. [Stop conditions](debugger.md) use the PC and event facts passed by value. The host can end an execution slice after event delivery or before fetch. It has no control path into the CPU. AJ labels are opt-in and meaningful only with the corresponding firmware revision. Observation must remain independent of clocking, interrupt delivery and control flow.

### Physical cluster outputs

The [motor controller](../packages/mpc5606s/src/motor.rs) decodes signed PWM vectors at the programmed overflow boundary. An odd duty write arms a dual-bridge pair. The [stall detector](../packages/mpc5606s/src/stepper.rs) generates blanking and integration events without polling. See [PXD10RM chapters 35 and 36](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1136). Neither controller reads a firmware angle table. The GUI receives phase counts and [indicator outputs](../packages/ipc_core/src/fr33/outputs.rs) over the [session protocol](session.md).

In the interactive host the board runs between explicit requests. The window requests time slices at the selected rate. The desktop can skip presenting an intermediate display scan. Every instruction, motor update and scheduled device event still runs. App-side frame dimensions are checked against the display model limits before creating a native image.
