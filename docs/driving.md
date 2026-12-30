# Driving the virtual vehicle

The [vehicle crate](../packages/vehicle/src/lib.rs) supplies sensor data and a brake switch. The cluster decides whether to arm a test, how to measure it, what to save and what to draw. The desktop, session commands and scripts all use the same virtual clock and the same vehicle code. No physical CAN connection is involved.

## Try it on the Mac

Choose an appropriate firmware profile. The checks below used the original PBL, AJ application, RH graphics, the matching logical EEPROM, generated CAN, **Unused slots** and **LED drivers**. The selected communication and lighting assumptions are described in [board profiles](board_profiles.md) and [lighting](lighting.md). Different files may have different menus or refuse a test.

1. Switch on the ignition and start the engine with the start button. Select **Signals → Drive**. For these examples start at rest, with the virtual belt buckled, the service brake released and both the PCM and ABS online.
2. Watch the live IPC display. Use the wheel pad or hold **Option** with the arrow keys and **Return**. From the first row of the main menu, press **↓ ↓ →** for Track Apps.
3. Pick one route below. Choosing a preset fills the speed, RPM, duration and pedal settings. **Run ramp** starts the change. If paused, **Arm ramp** prepares it for resume. **Hold speed** stops a change early.

| Test | Keys from the top of Track Apps | Input after the firmware prompt |
| --- | --- | --- |
| Automatic Start | ↓ → ↓ → → OK | Wait for the acceleration prompt. Select **To 65 mph**, then run. |
| Countdown Start | ↓ → ↓ → ↓ → OK | Press OK again to begin the countdown. Run **To 65 mph** on green. |
| Brake Performance | ↓ ↓ → → OK | Run **To 70 mph**. When the IPC asks for braking, select **Brake to rest** and run again. |
| Accelerometer | → | Set the lateral and longitudinal inputs under **Signals → Modules**, or use the longitudinal input generated during a ramp. |

**Ground speed follows road speed** links the ABS estimate to PCM speed. Clear it to test independent values. **Speed status** and **Pedal status** are separate from the values. They allow the firmware to receive an unavailable input instead of a valid zero. The two status controls do not clear a guest warning or acknowledge an alert. The acceleration and brake scripts include negative cases with one status cleared.

The road, engine and longitudinal readouts show virtual inputs. The image comes directly from the [display controller](display.md). The cluster needles reflect the emulated motor outputs. To inspect a particular start, take a checkpoint on the ready screen before applying motion. Restoring returns the virtual modules and clock to that point too.

## Repeat without a GUI

```sh
cargo run --release --locked --offline -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --led-pair --dimmer 12 --scenario example_assets/scenarios/acceleration.ipc --artifacts auto-run
```

Use a fresh output directory for each test and keep it private. For commands and comparisons see [scenarios](scenarios.md). To issue a single segment in an existing session, send `ramp 10461 5800 6500` then `run 3250`. At that boundary the reference host reported 52.31 km/h, 3,325 RPM and 3,250 ms remaining. `ramp stop` holds the current speed and RPM. `ramp 0 850 4000 brake` applies the virtual pedal during a four-second change to rest. See [the protocol](session.md) for all fields.

| Script | Observation with the reference files, fixed timing |
| --- | --- |
| [acceleration.ipc](../example_assets/scenarios/acceleration.ipc) | The initial OK left the prompt unchanged after speed status expired. With normal status the IPC recorded 6.0 s at 60 mph. Both checkpoint branches had identical frame bytes, CAN CSV and end tick. |
| [countdown.ipc](../example_assets/scenarios/countdown.ipc) | The cluster drew its staging, amber and green lights. The resulting display reported 6.0 s at 60 mph. |
| [braking.ipc](../example_assets/scenarios/braking.ipc) | Without pedal status the IPC displayed Test Canceled. With the pedal signal, the result read 3.5 s, 145 ft and 0.81 g. |

Those numbers were read from the captured screens. The scripts compare input fields, completion and observable changes such as LCD differences. They do not recognize text or insert the expected times into a frame. Visual confirmation still matters.

## Motion and input ownership

[Speed ramps](../packages/vehicle/src/drive.rs) interpolate from the current speed and RPM to independent targets. Timing is in virtual milliseconds. Road speed and ground speed use hundredths of km/h. The acceleration input is the rate of speed change divided by 9.80665 m/s² and rounded to a hundredth of a g. The [network](../packages/vehicle/src/network.rs) integrates the area under the linear speed curve. A caller advancing a segment in smaller slices should get the same distance count.

A ramp temporarily owns speed, RPM, longitudinal acceleration and, optionally, the pedal. Finishing or stopping a segment restores the previous pedal and acceleration settings. A valid manual edit to one of these four inputs ends the segment. A rejected edit leaves it alone. Other signals can still change independently. Key-off ends the segment. Replacing a segment uses the current point as the new starting value.

An embedding application can depend on just `vehicle` and `can`. No GUI, CPU or images are needed.

```rust
use vehicle::{RampTarget, Vehicle};
let mut car = Vehicle { rpm: 850, ..Default::default() };
car.start_ramp(0, RampTarget {
    speed_centi_kph: 10461,
    rpm: 5800,
    duration_ms: 6500.try_into().unwrap(),
    brake: false,
});
for ms in 0..=6500 {
    car.advance(ms);
    if let Some(frame) = car.frame(ms) {
        // Queue this sample on the virtual wire in your host.
        let _ = frame;
    }
}
assert_eq!(car.rpm, 5800);
```

## How the two signals were identified

A local instruction trace started at the same prompt and virtual tick with and without the OK switch. The pressed branch read a validity byte and a 16-bit sample. Observing data transfers during the next vehicle update linked both to the acceleration message. A separate two-bit input was read by Brake Performance. Changing only the generated [ABS frames](../packages/vehicle/src/abs.rs) produced the effects below. No status was written directly to guest RAM.

| AJ observation | External model | Remaining uncertainty |
| --- | --- | --- |
| The timer checked status and a big-endian value before arming. A controlled 12.34 km/h sample reached the same input as 1234. | CAN1 `0x076`, seven bytes every 20 ms. Byte 2 bit 5 supplies the assumed status. Bytes 5–6 carry estimated speed. | Timing and precise status semantics need a capture. The controller already received two acceleration channels in this message. |
| The brake test canceled when a second signal was unavailable. With an available switch it waited for braking, then recorded deceleration. | CAN1 `0x108`, eight bytes every 40 ms. Byte 1 bit 2 supplies status. The high two bits of byte 4 encode released or pressed. | Sender identity and period are provisional. The virtual ABS supplies both frames. Other fields remain zero in this experiment. |

Byte and bit indices are zero based, with bit 0 the least significant bit of a byte. A [2015 owner’s manual](https://www.fordservicecontent.com/Ford_Content/Catalog/owner_information/2015-Mustang-Owners-Manual-version-2_om_EN-US_12_2014.pdf#page=91) describes the menu choices. A [different Ford/Lincoln network reference](https://cargeek.org/can/ford-lincoln-base-pt) lists comparable speed and acceleration scales with different message layouts. The locations used here rely on AJ observations. They are not a platform-wide signal database.

See VEH-09 through VEH-11 in [the ledger](restrictions.md). This is a test input generator. No real engine, brake torque, traction, gearing or tire physics were inferred. Reproduce the deterministic checks with `cargo test --locked --offline -p vehicle --test drive` and `cargo test --locked --offline -p full_emulator --test session drive`. The optional native test is `./build-mac.command --test /path/to/local.ipcprofile --drive`.
