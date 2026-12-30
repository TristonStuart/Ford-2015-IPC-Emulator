# Execution model

```text
full_emulator
  bench ── vehicle (scheduled PCM, BCM, ABS, SCCM, RCM inputs)
    │   └─ debugger (passive CPU observations)
    │
    └─ ipc_core::Machine
          ├─ e200::Processor ↔ fr33::Board through e200::Bus
          │                   ├─ program, SRAM, graphics, data flash
          │                   ├─ serial pins ↔ external EEPROM
          │                   ├─ auxiliary clocks → eMIOS → SIUL and SGL
          │                   └─ mpc5606s::Peripherals ↔ can::Frame
          └─ display::Scanout → compositor → RGBA → host
```

### Single-instruction contract

[Machine::step](../packages/ipc_core/src/machine.rs) fetches and executes one instruction and retires it only on success. The next boundary advances the virtual clock, services due peripheral events, handles reset or accepts an enabled external interrupt, then returns a small event record. Multi-register operations may already have produced partial bus effects when a subsequent transfer faults. Discard or inspect a stopped experiment rather than blindly retrying the instruction.

The core has no host clock. Board deadlines advance on the guest timeline. The host [bench](../full_emulator/src/bench.rs) schedules one vehicle phase per modeled millisecond and samples the display when a scan completes. Host pacing may sleep. It never skips CPU instructions. DMA is currently synchronous. See [assumptions](restrictions.md).

### Two time units

- **Reference ticks** measure elapsed board time at `ipc_core::REFERENCE_HZ` (64 million per second). `Machine::cycles()`, event deadlines returned by `Peripherals::deadline()`, traces, EEPROM write time and host pacing use this unit. Existing callers can keep their timestamps.
- **System cycles** drive instruction cost, PIT, STM, ADC and sound duration counters. The model begins on the internal 16 MHz source in DRUN. The [mode controller](../packages/mpc5606s/src/mode_entry.rs) latches the requested mode on the second matching control write. It schedules oscillator stabilization, PLL acquisition and switching independently of firmware polling. Missing sources can keep the board waiting.
- [Clock conversion](../packages/mpc5606s/src/clocks.rs) preserves elapsed whole system cycles at each transition and carries fractional tick remainders between instructions at a fixed frequency. A timer with 100 cycles remaining still has 100 cycles to run after the switch. The corresponding reference deadline changes. Four modeled CPU cycles take 16 reference ticks at reset and four ticks at 64 MHz.
- **Auxiliary clock inputs** drive the two eMIOS banks. Keep the selected nominal parent rate and its divider as a ratio until computing deadlines. Counter matches, delayed pin changes and sound gate transitions are resolved in tick order between instructions. The processor samples interrupt eligibility after this work.
- `Bench::run_ms` advances to the first instruction boundary at or beyond the requested virtual duration. `Bench::run` counts retired instructions. Setting `--speed` changes host pacing only. The LCD and CAN models currently keep their own nominal timing across source changes.

### Physical inputs and observation

The board applies idle pin levels and analog inputs. A GPIO selector changes the level at ADC channel 37. The [converter](../packages/mpc5606s/src/adc.rs) handles sampling, result flags, chain completion and interrupts. Reading a data register from guest code consumes its validity flag. A debugger using `Board::peek` leaves it alone. Peeks include time-derived PIT, STM and eMIOS counts and never acknowledge a pending interrupt.

The [interrupt controller](../packages/mpc5606s/src/interrupts.rs) selects the highest enabled priority above the current threshold, breaking ties by vector number. In software vector mode a guest read of the acknowledge register saves the prior priority. Hardware vector mode acknowledges at entry. After end-of-interrupt a level request can be selected again if the guest has yet to clear its source. Pulse-only devices are listed under INTC-01 in the [ledger](restrictions.md).

### Peripheral access outcomes

`UnsupportedRegister` means a register or operation lacks an implementation. `TransferError` means a peripheral model asserted a bus error. Both stop strict execution while CPU exception delivery remains incomplete. The [MMIO and PWM reports](emios.md#reading-a-run) separate the two classes and expose internal channel state. Compatibility mode counts both. A missing eMIOS slot has no register storage even in compatibility mode. See BUS-01 and BUS-02 in the [ledger](restrictions.md).

### Starting and resetting

- **Reset** requires a PBL. Read its initial program counter at offset 4. There is no check for a known application, no firmware hash requirement, no code patch and no automatic switch to application-only mode. A damaged vector can produce a fetch stop.
- **Application** requires the EXE and an explicit host selection. The EXE footer supplies the entry. Low program flash stays erased. Supplying a PBL with this mode is an input error.
- A controller reset constructs new CPU state at the configured experiment entry. Device state is reset, persistent chip contents remain, and a provisional area of SRAM survives. Time and total retired instruction counts continue. The last reset source is reported separately from the guest-visible reset latch.
- Ignition is an external signal. A fresh machine is the current cold-start boundary. Power loss, wake behavior and a complete low-power state machine remain open.

### Rendering

The [compositor](../packages/display/src/compositor.rs) interprets the latched DCU configuration, reads the selected image ranges and applies palette, alpha, key and priority rules. Pixel reads have no guest MMIO side effects. Layer omissions are counted. A black screen, including one that never becomes populated, is an observable result. Only the optional host capture request ends a run on display contents.

### Debugging

Core inspection exposes register state, event results, storage peeks and device counts. The independent [debugger](../packages/debugger/src/lib.rs) receives immutable registers and returns a first-visit record. It has no control path into the CPU. AJ labels are opt-in and meaningful only with the corresponding firmware revision. Observation must remain independent of clocking, interrupt delivery and control flow.
