# Key-off, standby and CAN wake

Turning off the ignition changes what the other modules send. The running program decides what happens to its display, whether to arm a wake input and when to request a low-power mode. Turning off the app ends the board session and loses unsaved state.

## Try it

Without any vehicle files, run these short checks from the project root.

```sh
cargo test --locked --offline -p mpc5606s --test standby
cargo test --locked --offline -p full_emulator --test power
```

[The synthetic ROM](../full_emulator/src/synthetic.rs) writes both sides of the SRAM retention boundary and arms a falling edge on PB10. Its last store completes the mode request. [The host tests](../full_emulator/tests/power.rs) verify that no fetch or history entry occurs while asleep. They exercise both CAN wires and the three CPU timing profiles.

For the AJ/RH experiment on Mac, use PBL reset, the **Unused slots** profile and a complete local set of images. Turn the ignition on, start the engine and set **Signals → Send after key-off** to **10 seconds**. Switch off. Leave the controls untouched for about 100 modeled seconds. The lower status bar changes to **IPC standby** if the processor stops. A paused session also freezes the virtual car. Resume before expecting a wake event.

Use **View → Processor → Standby entry** to inspect the boundary. While stopped, select **Guest reset**, arm it, press the power button and resume. Inspect the reset cause and program counter before the restarted processor has executed anything. The monitor reports the live wake register and the last wake snapshot separately.

A native smoke test is available for that specific input profile.

```sh
./build-mac.command --test /path/to/your.ipcprofile --power-cycle
```

## Reproduce in another host

Write these commands through the [session protocol](session.md). Read a complete response after each `run` or `step` before sending the next batch. The units are modeled milliseconds.

```text
run 4500
set rpm 800
set belt 1
run 3500
set rpm 0
set ignition 0
break standby
run 150000
save
run 300000
send 0 s 123 0011
run 4
break reset
send 1 s 321 22
run 4
restore
set ignition 1
run 4800
quit
```

Check for `stopped=standby` before continuing the experiment. Compare `ops`, `scans` and `irq` before and after the long hold. In this setup there is no assigned CAN0 wake pad. The CAN1 frame produces `reset=StandbyWake` and `wakeFlags=32`. Restore returns to the sleeping checkpoint for an independent ignition trial. A raw frame can supply an edge even if no mailbox would accept the frame.

## What each package owns

| Layer | Observable behavior |
| --- | --- |
| [Virtual car](../packages/vehicle/src/network.rs) | A shared inactivity interval affects only the five built-in senders. Body changes restart it. A hazard request with the BCM online sustains traffic. Playback and other nodes have separate lifetimes. |
| [Board](../packages/ipc_core/src/fr33/mod.rs) | CAN1 RXD taps PB10. This physical routing is an assumption. A peripheral-only fixture can select another documented wake pad with `set_can_wake_pad`. |
| [Wire input](../packages/mpc5606s/src/wakeup/receiver.rs) | Evaluate the first unlatched enabled bit transition. Clearing WISR or changing the configuration during a transfer also evaluates remaining bits. Direct decoded injection has no wire timing. |
| [Mode controller](../packages/mpc5606s/src/mode_entry.rs) | Gate entry on the paired ME_MCTL request, mode enable and absence of an active wake. Run and low-power selectors are different fields of ME_PCTL. A completed low-power entry leaves I_MTC clear. |
| [Scheduler](../packages/mpc5606s/src/scheduler.rs) | Stop system clocks, the watchdog, DCU, DMA and main-domain timers. Continue external links and selected always-on devices. The external chip can finish an already started operation. |
| [Wake reset](../packages/mpc5606s/src/standby.rs) | Sample WISR before firmware can clear it. Restore modeled PD0 state. Keep the first 8 KiB of SRAM, external EEPROM and physical rotor positions. Enter DRUN through the selected reset entry. A wake reset does not set the software reset bit. |
| [Host](../full_emulator/src/bench.rs) | `run_ms` continues external time through standby. Slot-only runs return `Progress::Standby`. An inactive scanout clears the host image. The debugger records actual attempted instructions only. |

For a custom host, use finite reference deadlines with `Machine::run_to_event`. During standby it can report zero attempted slots while time advances. `Machine::advance_standby` stops at the first device deadline or caller boundary. Continue until the requested tick or wake. `step_event` only samples a wake already asserted at that tick.

## Observations and limits

| Simulated traffic after key-off | AJ/RH result with fixed timing |
| --- | --- |
| 5 seconds | Transmission stopped. The CPU still ran after 600 seconds. A door input resumed firmware traffic. |
| 10, 12 or 13 seconds | STANDBY at approximately 96.22 seconds after key-off. A new CAN1 edge woke the board. |
| Always | Traffic continued and the 35-second door test stayed active. |

The 10-second default is a repeatable bench condition. The 96.22-second delay is a measured result of running these images in this model. Neither is a vehicle specification or a timer that forces the guest to change state. A separate 10-second run under the board timing experiment reached standby at about 96.20 seconds. Repeating the fixed-timing test across two wake resets held the same idle and parked needle readings. These are emulator regressions. Confirmation still needs a physical key-off trace and the transceiver schematic.

See [MODE-01, MODE-04, MODE-05, WK-01–03, RTC-01, RESET-01, PIN-02, MOTOR-05 and VEH-04](restrictions.md). Important gaps include alternate backup-RAM boot, exact power-domain and oscillator sequencing, transceiver voltage, brownout, segment-LCD retention, HALT and STOP. A different boot image, traffic schedule or timing profile may produce different behavior.

The register model follows the PXD10 manual for [low-power mode entry](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=945), [LP_PC and PCTL](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=938), [the reset sequence](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1113) and [wake input mapping](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1248). The chip revision and PCB routing remain provisional.
