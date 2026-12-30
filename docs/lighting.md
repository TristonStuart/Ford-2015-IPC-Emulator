# Gauge lighting and MyColor

On the Mac, **MyColor** beside the dial switch shows live outputs and controls the virtual dimmer and parking lights. Firmware profiles without a previous device choice now use **LED drivers**. Check the selection in **Firmware Profile → Timing and buses → I²C1**. With the reference AJ/RH inputs in the Unused slots experiment, start the cluster, dismiss the initial prompt and select **Night** on the Mac, or leave **Auto** selected and enable **Parking lights**. Open **Settings → MyColor → Gauge Color** using the wheel. Press OK on a color. The two dials respond to the electronics driven by the running firmware. The LCD still comes from DCU scanout.

The same controls appear in **Signals → Modules → BCM**. The hardware monitor shows the two drivers' group levels, estimated RGB drive and white pulse-width modulation (PWM). The saved color may still be Purple while the active drivers are both white. No menu label, pixel sample or firmware address selects a dial color.

To retain a choice after closing the worker, let the guest finish its writes. Save a [virtual EEPROM copy](eeprom.md) and choose that copy in the next profile. A checkpoint is useful for testing several colors from the same menu. Input files are never changed by guest writes.

## Day and night

Auto follows the parking-light switch as a proxy for dusk. The desktop starts with that switch off. Day and Night override the proxy independently of the lamps. The virtual BCM remembers one brightness level per range. The BCM sends a lighting input and the firmware decides what to illuminate. The app shows the most recent delivered code, which can differ from the controls when the BCM is offline or the bench is paused.

| Requested state | CAN1 `0x3B3` byte 3, decimal | Observed AJ/RH response |
| --- | --- | --- |
| Key-off, parking lights off | 0 | Normal shutdown. Sending zero while still powered can retain a previous brightness or RGB state. |
| Night | 1–12 | MyColor available. The saved color drives the dials, with dedicated white channels when White is selected. |
| Day | 13–18 | White drivers active, both RGB groups at zero. The firmware rejects MyColor adjustments in daylight. |

The [S550 field report](https://www.mustang6g.com/forums/threads/shelby-styled-shift-light.143463/page-3) suggested the two ranges on a digital cluster. Testing the analog AJ/RH firmware with parking both on and off confirmed the split. Codes 13 through 18 produced white readings of 9,828, 16,382, 36,042, 47,183, 59,634 and 65,535 on both sides. The old flat white gain clipped all six levels. The renderer now uses a continuous curve for the white channel. Screen brightness is an estimate.

The cluster keeps transmitting its saved choices on `0x3C8` in daylight. The [cabin preview](../full_emulator/macos/MyColor.swift) requires a delivered night request in addition to that setting. The gauge faces still follow the driver outputs. No host check prevents the firmware from commanding a warning color.

Use [day-night.ipc](../example_assets/scenarios/day-night.ipc) to test transitions, forced daylight with the lamps on, the two dimmer memories and checkpoint restore. Replace the local filenames with your inputs.

```sh
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --led-pair --scenario example_assets/scenarios/day-night.ipc
```

## Select the experiment

| I²C1 choice | Portable bench | Effect |
| --- | --- | --- |
| Open | Default | No devices at the two addresses. The original neutral artwork remains available. |
| Test pair | `--i2c-device 1:60 --i2c-device 1:61` | Byte-indexed fixture at each address, for bus experiments. |
| LED drivers | `--led-pair` | Two independent 16-channel devices with output latches. Auto starts in daylight. `--dimmer 12` reproduces the earlier forced night level. |

The CLI defaults to the open bus. On Mac an explicit Open or Test pair still applies. In a pre-lighting profile with neither `ledDrivers` nor `i2cFixtures`, the LED pair changes startup timing. Select Open to reproduce older captures. The synthetic LCD always starts without the pair. The pair cannot replace a device already assigned to either address. In replay-only mode the CAN recording supplies the illumination request. Choose the same I²C configuration used when making the recording. The presence of peripherals affects acknowledgements, interrupts, DMA service and timing.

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

## Printed scales and lamps

The [GT350 overlay](../full_emulator/macos/Cluster.swift) uses a 0–9 tach with half steps and a 0–200 mph speedometer. The US Shelby photo shows a short, diagonally printed red band with a separate terminal tick. The band begins at 8,250 RPM, 100 degrees clockwise from vertical on the assumed 240-degree sweep. The [Ford GT350 supplement, engine specifications](https://www.fordservicecontent.com/Ford_Content/Catalog/owner_information/2015-2016-Mustang-Shelby-GT350-Supplement-version-1_su_EN-US_07_2015.pdf#page=11) also gives a lower limit for cold oil. A printed mark has no effect on the PCM, the guest or the shaft angle. Switching faces leaves GT firmware calibrated as GT.

For the [lamp layout](../full_emulator/macos/Telltales.swift), the reference GT lamp check at 1.8–2.3 seconds places tire pressure and belt left of ABS, the brake warning to the lower left of the tach hub, the airbag lower still and the engine symbol to the lower right. The artwork and prior exterior lamp comparison place high beam left of the hub, parking below it, and fog on the speedometer above the fuel gauge. The arrows share the selector row, outside the two stability symbols. The black pointer can cover a stencil just as in the reference. These 13 symbols still use the [individual pin levels](../packages/ipc_core/src/fr33/outputs.rs). The GT350 shares that provisional lamp map. It does not suppress a gear indication sent by the loaded firmware.

## Ambient lighting

The [2015 Mustang manual](https://www.fordservicecontent.com/Ford_Content/Catalog/owner_information/2015-Mustang-Owners-Manual-version-3_om_EN-US_03_2015.pdf#page=94) describes separate gauge and ambient choices. The reference application also offers three editable slots. In the cluster's **Settings → MyColor → Ambient Light**, enable the light, choose a dim level, then open **Ambient Color**. The Mac shows an approximate cabin reflection under the instrument housing, outside the dials and LCD. The three small swatches on the MyColor control report tach, speedometer and ambient output.

The [passive decoder](../packages/vehicle/src/mycolor.rs) follows the original IPC's successfully transmitted standard CAN1 `0x3C8` frames. This is an inference from changing one menu field at a time on AJ/RH. The [bench](../full_emulator/src/bench.rs) observes completed transmissions only. External injections, failed sends, other IDs, extended frames and remote requests never set the preview. This selection has no effect on traffic, processor instructions or acknowledgements.

Byte indices count from zero and bit zero is the least significant bit of its byte.

| Field | Observed source |
| --- | --- |
| Ambient selection | Byte 2 high nibble. Zero means off. Byte 0 bit 6 selects custom levels instead. |
| Ambient dim | Byte 0 bit 1, one for Low |
| Ambient custom R, G, B | Byte 1 low and high nibbles, then byte 0 bits 4–2 |
| Gauge selection | Byte 5 low nibble. Byte 3 bit 0 selects custom levels. |
| Gauge custom R, G, B | Byte 5 high nibble, then byte 4 low and high nibbles |

An inactive field can retain an earlier value. The custom levels identify a mix. The observed fields cannot distinguish two slots containing the same mix. The [session](session.md#mycolor-requests) exposes the last command and transfer tick. The panel's live left and right swatches always use the two LED drivers and white channels. With the reference profile the tach switched to red between 6,500 and 6,501 RPM on an ascending input sweep. The speedometer remained purple. Once RPM came down the previous color returned. There is no host RPM threshold.

[MyColor.swift](../full_emulator/macos/MyColor.swift) shows the cabin at night when the instrument backlighting or the parking telltale is active. The preview uses illustrative sRGB values. Its low setting and the region beneath the dials are visual estimates. There is no measured cabin light output or independent halo setting in the tested menu. The LCD stays entirely under the display controller.

To repeat the [ambient and warning checks](../example_assets/scenarios/ambient.ipc), use the reference AJ/RH inputs, initial Purple choices and High ambient level with custom slot 1 at R1 G5 B5.

```sh
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --led-pair --dimmer 12 --scenario example_assets/scenarios/ambient.ipc
```

## Observations and uncertainties

The register layout, address pair, write lengths, per-output gains, PWM ranges and all-channel clear agree with the 16-output family. A PCB photograph or part marking is still needed to identify the exact silicon. The left/right assignment, wiring, optical gains, reset and power rails remain provisional. See [LED-01 through LED-06, COLOR-01 through COLOR-03, VEH-05 and VEH-12](restrictions.md).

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
