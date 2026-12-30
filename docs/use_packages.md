# Reuse the code

Each crate has a single owner and explicit Cargo path dependencies. There is no code generation or required build step outside Cargo. Use a local path dependency in your own Cargo.toml, or copy the folders listed here with the workspace manifest and license. Keep the relative layout when copying. Set your new workspace members and default member to the crates you retained.

| Crate | Direct local dependencies | Public starting point |
| --- | --- | --- |
| e200 | none | [Processor, Bus, Registers](../packages/e200/src/lib.rs) |
| images | none | [ImageSet, Boot, Slot, decode_vbf, as_built](../packages/images/src/lib.rs) |
| can | none | [Frame](../packages/can/src/frame.rs) |
| vehicle | can | [Vehicle, Button](../packages/vehicle/src/lib.rs) |
| display | none | [Scanout, Framebuffer, render](../packages/display/src/lib.rs) |
| mpc5606s | e200, can | [Peripherals, Coverage, ClockConfig, ResetCause](../packages/mpc5606s/src/lib.rs) |
| ipc_core | images, e200, can, mpc5606s, display | [Machine, Event](../packages/ipc_core/src/machine.rs) |
| debugger | e200 | [Trace](../packages/debugger/src/lib.rs) |
| full_emulator | images, ipc_core, display, vehicle, debugger | [Bench, ClockObservation, Pacing, Progress](../full_emulator/src/lib.rs) |

For example, for an application next to the checkout use

```toml
[dependencies]
ipc_core = { path = "../Ford-2015-IPC-Emulator/packages/ipc_core" }
images = { path = "../Ford-2015-IPC-Emulator/packages/images" }
```

```rust
use images::{Boot, ImageSet, Slot};
use ipc_core::{Coverage, Machine};

fn main() {
    let mut images = ImageSet::default();
    let pbl = std::fs::read("pbl.bin").expect("choose a local PBL");
    images.put(Slot::Pbl, &pbl).unwrap();
    let mut m = Machine::new(&images, Boot::Reset, Coverage::Strict).unwrap();
    let outcome = m.run(100_000);
    println!("PC {:#010x}, result {outcome:?}", m.regs().pc);
}
```

- For a different oscillator, pass an `ipc_core::ClockConfig` as the fourth argument to `Machine::with_clocks`. Use `crystal_hz: None` for an absent external source. Inspect `machine.board().peripherals().system_hz()` and `clock_phase()`. [Clock tests](../packages/mpc5606s/tests/clocks.rs) cover source changes and interrupted startup.
- For waveform inspection, take a reference timestamp with `machine.cycles()`. Pass that tick to `machine.board().peripherals().emios_channel(module, channel, tick)` or `sound_signal(tick)`. These are passive views of the current state. Use `emios_pin(pad)` or `sound_pin(pad)` for current pin routing. The [package map](emios.md#code-and-checks) lists the counter, signal and routing code.
- For a sensor, call `machine.drive_analog(channel, code)` before the sampling deadline. It returns false for unsupported channels or levels outside 0–1023. The FR33 selector can change channel 37 on a later GPIO transition. [ADC tests](../packages/mpc5606s/tests/analog.rs) demonstrate the difference between sampling and conversion completion.
- For a different CPU board, implement [Bus](../packages/e200/src/bus.rs) and pass it to `Processor::step`. Use [instruction tests](../packages/e200/tests/instructions.rs) as examples.
- For a display application, call `display::render(machine.board())` when `event.scan` is true. Present the returned RGBA buffer. Do not let the GUI advance hardware time.
- For a virtual module, create ordinary frames from the module's own configuration. Use `machine.receive` at the desired reference tick and consume `event.transmitted`. Never look up the expected ID in guest application tables to generate a matching input.
- For debugging, call `Trace::observe` with immutable CPU registers, retired count and reference ticks. The same stimulus must produce the same outcome with the observer disabled.

The CAN crate currently defines data frames. A full bus scheduler, OBD adapter, host serial transport and desktop GUI are pending milestones. Avoid assuming end-to-end support from the presence of a data type.
