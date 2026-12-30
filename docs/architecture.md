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
          │                   └─ mpc5606s::Peripherals ↔ can::Frame
          └─ display::Scanout → compositor → RGBA → host
```

### Single-instruction contract

[Machine::step](../packages/ipc_core/src/machine.rs) fetches and executes one instruction and retires it only on success. The next boundary advances the virtual clock, services due peripheral events, handles reset or accepts an enabled external interrupt, then returns a small event record. Multi-register operations may already have produced partial bus effects when a subsequent transfer faults. Discard or inspect a stopped experiment rather than blindly retrying the instruction.

The core has no host clock. Board deadlines advance on the guest timeline. The host [bench](../full_emulator/src/bench.rs) schedules one vehicle phase per modeled millisecond and samples the display when a scan completes. Host pacing may sleep. It never skips CPU instructions. DMA is currently synchronous. See [assumptions](restrictions.md).

### Starting and resetting

- **Reset** requires a PBL. Read its initial program counter at offset 4. There is no check for a known application, no firmware hash requirement, no code patch and no automatic switch to application-only mode. A damaged vector can produce a fetch stop.
- **Application** requires the EXE and an explicit host selection. The EXE footer supplies the entry. Low program flash stays erased. Supplying a PBL with this mode is an input error.
- A controller reset constructs new CPU state at the configured experiment entry. Device state is reset, persistent chip contents remain, and a provisional area of SRAM survives. Time and total retired instruction counts continue. The last reset source is reported separately from the guest-visible reset latch.
- Ignition is an external signal. A fresh machine is the current cold-start boundary. Power loss, wake behavior and a complete low-power state machine remain open.

### Rendering

The [compositor](../packages/display/src/compositor.rs) interprets the latched DCU configuration, reads the selected image ranges and applies palette, alpha, key and priority rules. Pixel reads have no guest MMIO side effects. Layer omissions are counted. A black screen, including one that never becomes populated, is an observable result. Only the optional host capture request ends a run on display contents.

### Debugging

Core inspection exposes register state, event results, storage peeks and device counts. The independent [debugger](../packages/debugger/src/lib.rs) receives immutable registers and returns a first-visit record. It has no control path into the CPU. AJ labels are opt-in and meaningful only with the corresponding firmware revision. Observation must remain independent of clocking, interrupt delivery and control flow.
