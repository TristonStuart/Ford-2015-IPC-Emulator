# Gauge lighting and MyColor

Choose **Firmware Profile → Timing and buses → I²C1 → LED drivers**. With the reference AJ/RH inputs in the Unused slots experiment, start the cluster and dismiss the initial prompt. Open **Settings → MyColor → Gauge Color** using the wheel. Press OK on a color. The two dials respond to the electronics driven by the running firmware. The LCD still comes from DCU scanout.

The **Signals** page exposes the BCM panel dimmer. With the driver pair selected, the desktop starts at level 12. A setting of zero can produce different day or retained-light behavior depending on the previous inputs and firmware state. The monitor shows each driver's group value, estimated RGB drive and white pulse-width modulation (PWM). No menu label, pixel sample, file name or known instruction address selects a color.

To retain a choice after closing the worker, let the guest finish its writes. Save a [virtual EEPROM copy](eeprom.md) and choose that copy in the next profile. A checkpoint is useful for testing several colors from the same menu. Input files are never changed by guest writes.

## Select the experiment

| I²C1 choice | Portable bench | Effect |
| --- | --- | --- |
| Open | Default | No devices at the two addresses. The original neutral artwork remains available. |
| Test pair | `--i2c-device 1:60 --i2c-device 1:61` | Byte-indexed fixture at each address, for bus experiments. |
| LED drivers | `--led-pair` | Two independent 16-channel devices with output latches. Use `--dimmer 12` to reproduce the desktop's initial night level. |

The CLI and earlier saved profiles retain their open-bus default. The pair cannot replace a device already assigned to either address. In replay-only mode the CAN recording supplies the illumination request. Choose the same I²C configuration used when making the recording. The presence of peripherals affects acknowledgements, interrupts, DMA service and timing.

```sh
cargo run --release --locked --offline -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --led-pair --dimmer 12 --until-screen --idle-ms 2000 --lighting-report levels.csv --pwm-report pwm.csv --frame panel.bmp
```

`levels.csv` contains 32 rows. Address is seven-bit. Mode, PWM, current setting (IREF), and group duty belong to the external driver. `drive_q16` is the estimated mean channel output on a scale of 0–65535. `white_q16` repeats the corresponding timer duty for comparison. The BMP contains only firmware pixels. The [session fields](session.md) let other hosts consume the same optical inputs.

## Trace the signal

1. [The virtual BCM](../packages/vehicle/src/bcm.rs) sends the dimmer input in byte 3 of CAN1 frame `0x3B3`, numbering from zero. The [community Ford message notes](https://github.com/v-ivanyshyn/parse_can_logs/blob/master/Ford%20CAN%20IDs%20Summary.md?plain=1) suggested a candidate field on another vehicle. The response range below was tested in this emulator. No external brightness lookup table is applied.
2. Guest code processes the input and drives the [MCU I²C master](../packages/mpc5606s/src/i2c.rs). The [bus](../packages/i2c_bus/src/lib.rs) calls the addressed devices after the timed byte transfer. A missing listener cannot acknowledge.
3. [The external devices](../packages/i2c_bus/src/pca995x.rs) implement the [NXP PCA9952/55 register layout](https://www.nxp.com/docs/en/data-sheet/PCA9952_PCA9955.pdf#page=10), including shared addresses, control-pointer auto-increment ranges, group dimming and blink, individual PWM and current, output changes on acknowledgement or STOP, and the general-call reset. Two devices can receive the same group write.
4. [The FR33 board](../packages/ipc_core/src/fr33/lighting.rs) combines the two responsive RGB groups per device. The provisional pairs are channels 8–10 and 13–15 on 0x60, and channels 7–9 and 13–15 on 0x61. Selecting White zeroed the RGB drive and activated eMIOS1 channels 20 and 22. Their active comparator ratios provide separate white readings.
5. [The Mac renderer](../full_emulator/macos/PanelLighting.swift) estimates screen color from drive values. Changes invalidate only the background artwork. The red needles, warning telltales and firmware screen remain separate. These relative colors have no photometric calibration.

## Observations and uncertainties

The register layout, address pair, write lengths, per-output gains, PWM ranges and all-channel clear agree with the 16-output family. A PCB photograph or part marking is still needed to identify the exact silicon. The left/right assignment, wiring, optical gains, reset and power rails remain provisional. See [LED-01 through LED-05 and VEH-05](restrictions.md).

- On the AJ/RH run with the chosen EEPROM, dimmer inputs 0 through 12 produced 13 group drive levels. For example, at 1, 6 and 12 the group registers ended at 4, 29 and 120. The input byte remains available over its full range.
- Holding level 12 beyond key-off left the reference application awake for the 150-second observation. The ordinary BCM model returns to zero after ignition and parking lamps are off. **Hold dimmer at key-off** keeps the level in the emitted frames. The independent network inactivity timer still applies.
- A fresh worker reloaded the saved EEPROM from an earlier color selection and reported the same red drive on each device. Color changes in this run affected the real firmware output and saved chip contents. This result says nothing about the record layout in other firmware.
- With equal stimuli, the LED pair and the byte-register fixtures produced the same CAN, PWM, EEPROM and frame files in the reference menu trial. The open bus has different timing. Comparisons across profiles should include this selection.

## Add a different peripheral

The `i2c_bus` crate has no dependencies. Implement `Device` and `Clone`. Attach with `Machine::attach_i2c_device` before execution and inspect the typed device through `machine.board().peripherals().i2c_bus(port)`. Keep state in the device so a checkpoint clones it. See [the register-file example](../packages/i2c_bus/src/register_file.rs), [device tests](../packages/i2c_bus/tests/targets.rs) and [clocked controller tests](../packages/mpc5606s/tests/lighting.rs).

```sh
cargo test --locked --offline -p i2c_bus
cargo test --locked --offline -p mpc5606s --test lighting
```

For the private AJ/RH reference starting on Purple, the optional native check is `./build-mac.command --test /path/to/profile.ipcprofile --lighting`. This is a profile-specific regression. Users with another menu layout can run the device tests without any Ford files.
