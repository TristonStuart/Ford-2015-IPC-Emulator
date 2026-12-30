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

## Conversion order and timing

Call `Machine::drive_analog(id, code)` or send `analog 64 512` to a session. The value is an input to sample when selected. Setting it cannot start a conversion. Code 512 here means half of the 10-bit range. There is no assumed physical voltage for channel 64.

The [registers](../packages/mpc5606s/src/adc.rs) and [sequencer](../packages/mpc5606s/src/adc/conversion.rs) have separate roles. One mask pair selects a normal chain. Another selects a one-shot injected chain. A normal start uses the lowest selected channel first. An injection interrupts sampling or evaluation, keeps work already finished, converts its own list, and measures the interrupted channel again. A single abort moves to the next channel without writing a result. Aborting an injected chain over a suspended normal chain ends both. See [normal and injected operation](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=127) and [abort rules](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=128).

| Input IDs | Result addresses | Timing | Starting levels |
| --- | --- | --- | --- |
| 32–41, 43–48 | `0xFFE00180` through `0xFFE001C0` with a gap at `0xFFE001A8` | CTR1 | Board defaults on FR33 |
| 64–71 | `0xFFE00200` through `0xFFE0021C` | DSDR then CTR2 | Zero until driven |

[Table 5-5](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=135) gives distinct CDRs for the eight external selections. [Section 1.5.12](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=52) describes shared storage. The [pin list](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=101) also gives a different range for the internal inputs. The model uses the register table. ADC-08 explains the consequences for external wiring.

[Power-up delay](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=156) counts ADC periods. [External selection delay](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=155) counts system periods. At 16 MHz system and half-rate ADC, the default conversion takes 104 reference ticks. The sample closes at tick 20. DMA starts arbitration only after the result arrives at tick 104. In the [single-channel test](../packages/mpc5606s/tests/analog.rs), the next arbitration deadline is tick 112 whether the host crosses those phases in one step or two.

The [sequence tests](../packages/mpc5606s/tests/adc_sequences.rs) exercise preemption, aborts, pending starts, delays, result tags, interrupts and DMA. These are nominal device rules. [1M25V errata](https://www.nxp.com/docs/en/errata/MPC5606S1M25V.pdf#page=2) list exceptional abort and queue behavior in ERR004168, ERR003010 and ERR005569. The board revision is unknown. Those defects are outside this model.

## Timer starts

PIT channel 2 can start a programmed normal chain without raising a timer interrupt. TRGEN enables the input. In edge mode, EDGE selects the rising or falling transition. The program can keep scanning after one edge by setting MODE. Clearing MODE ends the scan after the current chain. In level mode, the requested level and NSTART must both be present.

This is an explicit choice between contradictory descriptions. [Device features §5.1.1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=123) specifies PIT channel 2 and normal conversions. [Figure 5-1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=124) labels PIT3 and includes injected triggers. The [selected route](../packages/mpc5606s/src/adc.rs) follows the device-specific feature list. [2M25V e3194](https://www.nxp.com/docs/en/errata/MPC5606S2M25V.pdf#page=2) also documents a trigger failure with unequal clocks. The model uses SYSCLK for the ADC bus, and the internal sampling divider is separate.

The [scheduler](../packages/mpc5606s/src/scheduler.rs) first presents each timer expiration to the DMA mux, then completes ADC work due on the same tick, then evaluates the trigger input. A simultaneous result therefore waits for the next periodic DMA grant. Previously elapsed pulses are resolved before a new clock policy applies. [ADC-10 and ADC-11](restrictions.md) record the unresolved routing and pulse timing. [Sequence](../packages/mpc5606s/tests/adc_sequences.rs) and [clock-gate tests](../packages/mpc5606s/tests/gates.rs) compare order and timing.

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
