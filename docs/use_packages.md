# Reuse the code

Each crate has a single owner and explicit Cargo path dependencies. There is no code generation or required build step outside Cargo. Use a local path dependency in your own Cargo.toml, or copy the folders listed here with the workspace manifest and license. Keep the relative layout when copying. Set your new workspace members and default member to the crates you retained.

| Crate | Direct local dependencies | Public starting point |
| --- | --- | --- |
| e200 | none | [Processor, Bus, Registers](../packages/e200/src/lib.rs) |
| images | none | [ImageSet, Boot, Slot, decode_vbf, as_built](../packages/images/src/lib.rs) · [ZIP VBF decoder](../packages/images/src/archive.rs) |
| i2c_bus | none | [Bus, Device, RegisterFile](../packages/i2c_bus/src/lib.rs) · [PCA9952/55](../packages/i2c_bus/src/pca995x.rs) |
| can | none | [Frame](../packages/can/src/frame.rs) |
| obdx_ft | can | [Virtual FT serial API](adapter.md) · [Connector wiring](adapter.md#connector-routing) |
| vehicle | can | [Vehicle, Button](../packages/vehicle/src/lib.rs) · [RampTarget](../packages/vehicle/src/drive.rs) · [MyColor](../packages/vehicle/src/mycolor.rs) · [BCM panel modes](../packages/vehicle/src/bcm.rs) |
| display | none | [Scanout, Framebuffer, render](../packages/display/src/lib.rs) |
| serial_nor | none | [Device, Page, Timing](../packages/serial_nor/src/lib.rs) · [external flash model](quadspi.md#external-array-and-write-timing) |
| mpc5606s | e200, can, i2c_bus, serial_nor | [Peripherals, Coverage, ClockConfig, ResetCause](../packages/mpc5606s/src/lib.rs) |
| ipc_core | images, e200, can, i2c_bus, mpc5606s, display | [Machine, Event](../packages/ipc_core/src/machine.rs) |
| debugger | e200 | [Trace](../packages/debugger/src/lib.rs), [Control, Target, Position](../packages/debugger/src/stops.rs) |
| full_emulator | obdx_ft, images, ipc_core, display, vehicle, debugger | [Bench, ClockObservation, Pacing, Progress](../full_emulator/src/lib.rs) |

When copying `full_emulator`, keep the [synthetic GT chip](../example_assets/2015_mustang_gt/README.md) at its existing path. The host embeds it for `--eeprom-example gt`. None of the reusable packages depends on it.

Use [session_drive.rs](../full_emulator/examples/session_drive.rs) for a standalone, standard-library-only Rust client. It drives an existing emulator process and can compare a second process a reply at a time. See [the build and run commands](performance.md#repeat-a-drive-or-compare-builds).

Use [the in-process session example](../full_emulator/examples/embedded_session.rs) for a small Rust host with vehicle controls and checkpoints. Use [scenario files](scenarios.md) to run the same command stream from the shell or CI. The [host source map](architecture.md#command-line-entry-points) separates argument parsing, construction, execution and file output.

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
- For a sensor, call `machine.drive_analog(channel, code)` before the [sampling deadline](sensors.md#conversion-order-and-timing). Channels 32–41 and 43–48 are internal. Channels 64–71 select external inputs. It returns false for unsupported channels or levels outside 0–1023. The FR33 selector can change channel 37 on a later GPIO transition. [ADC tests](../packages/mpc5606s/tests/analog.rs) demonstrate the difference between sampling and conversion completion.
- For a different CPU board, implement [Bus](../packages/e200/src/bus.rs) and pass it to `Processor::step`. Use [instruction tests](../packages/e200/tests/instructions.rs) as examples.
- For a display application, call `display::render(machine.board())` when `event.scan` is true. Present the returned RGBA buffer. Do not let the GUI advance hardware time.
- For a virtual module, derive frames from its own configuration. Use `machine.enqueue` and consume `event.traffic`. The [CAN guide](can.md) distinguishes timed delivery from direct device-level reception.
- For debugging, call `Trace::observe` with immutable CPU registers, retired count and reference ticks. The same stimulus must produce the same outcome with the observer disabled.

Use the [register dispatch module](../packages/mpc5606s/src/mmio.rs) to connect a new device and the [scheduler](../packages/mpc5606s/src/scheduler.rs) to supply its deadline. Add ordered device tests before changing the coverage ledger.

The [CAN guide](can.md) covers separate buses, clocking, frame formats and timed samples. The peripheral and virtual wire crates have no host transport dependency.
