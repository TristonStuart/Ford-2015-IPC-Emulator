# Gauge inputs and warnings

Use **Signals → Sensors** with generated vehicle traffic. The LCD on this page is the same live DCU scanout as the Display page. On the reference cluster, dismiss any key-on prompt, select Gauge Mode, press Right, then Down twice for Gauge Detail. Use the wheel buttons or Option + arrows and Option + Return to navigate on this page. The regular Cluster and Display pages still use unmodified arrows and Return.

## Separate input paths

| Control | Owner | Meaning |
| --- | --- | --- |
| Cylinder head | PCM, CAN1 `0x43E` | One-degree Celsius sample. Auto uses coolant +5. |
| Engine oil | PCM, CAN1 `0x156` | One-degree Celsius sample. Auto uses coolant +2. Firmware may display a range rather than a number. |
| Transmission | PCM, CAN1 `0x470` | One-degree Celsius sample. Auto uses coolant −6. |
| Boost / vacuum | PCM, CAN1 `0x43E` | Signed gauge pressure. Positive for boost, negative for vacuum. The desktop uses kPa and the [session](session.md) uses tenths of kPa. |
| Low oil pressure | PCM, CAN1 `0x421` | A switch. No fabricated numeric pressure, warning timer or icon. |
| Idle notice | PCM, CAN1 `0x421` | Request a countdown or the stopped-engine notice separately from the RPM and ignition controls. |
| Supply | Board ADC 36 | Raw 10-bit sample. The guest converts it to voltage and decides when to stop driving the panel. |
| Fuel A and B | Board ADC 33 and 34 | Two raw 10-bit samples. Set them before powering on for a cold reading. The cluster can smooth changes during a drive. |

The [PCM encoder](../packages/vehicle/src/pcm.rs) never consults the guest display or RAM. [Gauge inputs](../packages/vehicle/src/gauges.rs) use separate optional overrides. Automatic offsets are inherited assumptions for the parked bench. The [community message summary](https://github.com/v-ivanyshyn/parse_can_logs/blob/master/Ford%20CAN%20IDs%20Summary.md?plain=1) provides a comparison for Ford temperature conventions. All response examples below were observed in the local emulator. Actual calibration, units and message layouts can vary across vehicles.

On the board, analog inputs go to the [ADC](../packages/mpc5606s/src/adc.rs). This is not a battery, regulator or tank physics model. ADC codes are preferable to claiming a universal volts-per-count or gallons-per-count conversion. The fuel motor position comes from winding activity. The readings below are reference results, never inputs to the renderer.

## Analog watchdogs

The [four comparators](../packages/mpc5606s/src/adc.rs) are optional functions of the ADC. An analog watchdog raises a peripheral interrupt. It does not directly reset the controller or switch on a warning light. The program chooses what to monitor and how to respond.

For each index from 0 through 3 the guest programs TRC with the channel number and THREN, and THRHLR with two 10-bit limits. The comparison uses the sampled value at the end of conversion, independent of left justification and whether software has read an older result. Equality with a valid limit stays in range. A low violation latches bit `n` in WTISR, a high one latches bit `4 + n`. WTIMR gates the interrupt on vector 64 separately from normal conversion interrupt 62. Writing one to a status bit clears only that flag.

See [PXD10RM §5.3.4](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=139), [watchdog status and masks](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=154) and [threshold control](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=158). The [tests](../packages/mpc5606s/tests/analog.rs) program synthetic cases, including a new result that cannot replace an unread previous result. [ADC-05](restrictions.md) describes what happens with reversed limits and the missing external pin. This coverage makes no assumption about how a particular cluster detects low supply.

## Repeat an experiment

Use PBL reset, the AJ/RH example inputs, Unused slots and the LED pair. The optional native smoke test accepts `./build-mac.command --test /path/to/local.ipcprofile --sensors`. In a session, send one line at a time and consume the full reply after each `run`.

```text
run 3600
set rpm 850
set belt 1
tap ok
run 1900
tap right
tap down
tap down
run 2750
save
set head 80
set boost -600
run 1600
restore
set rpm 2200
run 2600
set oilLow 1
run 5000
tap ok
run 1200
set oilLow 0
run 3000
```

In this experiment the first change showed 176 °F and 17.8 inHg. From settled engine speed, the low-pressure prompt took roughly four modeled seconds. OK dismissed the prompt and the low-pressure indication remained until the input cleared. During a simultaneous RPM transition the warning appeared later. The timing is guest behavior, not a host delay.

Continue from the saved checkpoint with `restore`. Use `set oil 20`, `set trans 55`, `analog 36 690`, seven `tap down` commands and `run 4800`. The lower rows showed Low, 131 °F and 14.2 V. `analog 36 350` and `run 2400` stopped panel scans with the CPU still clocked. Returning to `analog 36 600` and running 3,800 ms restored the display at 12.4 V without an MCU reset. An independent high-code trial at 800 also stopped scans. These observations are not physical supply limits.

## Cold fuel readings

These five fresh starts used the same logical EEPROM, stationary car, 850 RPM and identical wheel inputs.

| ADC 33 | ADC 34 | Fuel shaft phase units | Firmware distance to empty |
| ---: | ---: | ---: | ---: |
| 300 | 300 | 8,255 | 171 mi |
| 540 | 540 | 2,079 | 35 mi |
| 150 | 150 | 13,343 | 277 mi |
| 490 | 300 | 5,965 | 118 mi |
| 300 | 490 | 5,440 | 106 mi |

Consider the saved history, wheel movement, filtering and signal timing before comparing another image. These channel roles are inferred. Neither the tank sender pin order nor the physical voltage divider has been independently measured. See [PIN-01, ADC-02 and VEH-06 through VEH-08](restrictions.md).
