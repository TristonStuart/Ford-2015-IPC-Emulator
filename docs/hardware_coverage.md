# Hardware coverage

The reference board is the FR33 cluster with a provisional MPC5606S-family model. No exact silicon revision has been confirmed. A normal boot tests a small subset of possible behavior. The [implementation ledger](restrictions.md) classifies specific host decisions and incomplete behavior.

| Subsystem | Evidence in this checkpoint | What is still open |
| --- | --- | --- |
| CPU | Mixed-width decoder, integer operations, memory transfers, condition flags, interrupts and normal startup execution. Local comparison to the earlier interpreter. | Independent instruction vectors, rare exceptions, reserved fields, cycle costs, alignment behavior and privilege semantics. |
| Reset and watchdog | Synthetic paired and incomplete mode requests, sticky reset flags, watchdog interrupt and subsequent reset. Original PBL reaches AJ entry and main in strict mode. | Power rails, shadow configuration, exact retention domains, on-chip ROM and shutdown. |
| Clock and mode entry | DRUN, RUN modes, timed crystal and PLL events, progressive switching, source loss at startup. | Measure external crystal and acquisition time. Validate active-source changes, gating and low-power modes. |
| Timers and interrupts | Four PIT timers, four STM compare channels, prescaler, rollover, priority and nesting, hardware and software vector dispatch. | Synchronization latency, pulse-only sources, debug freeze and exception timing. |
| Pins and wake | SIUL pin, parallel and masked writes, grouped edge interrupts, WKPU wake and interrupt masks. | Package-specific mux, filtering, low-power entry and exit, NMI delivery. |
| ADC | Internal software-triggered conversions, sampling deadlines, channel masks, read-to-clear validity, overrun protection, scan and chain events. | Validate board voltages and channel order. External triggers, injection and threshold handling are incomplete. |
| eMIOS | Two banks, independent auxiliary clocks, GPIO, buffered PWM, grouped flags and pin routing. Nine PWM channels active at the first local menu. | Confirm which slots are physically present. Other channel modes, input filtering, timed disable feedback and DMA requests are pending. |
| Sound logic | Two muxes, single or combined signal, periodic and timed gating, completion flag and interrupt. The guest selects pad 40 in the local run. | Analog filter, speaker, electrical timing and actual acoustic output. |
| Peripheral access | AJ triggers a [modeled transfer error](emios.md) at `0xC3FA0020`. The [three bus models](board_profiles.md) expose the 206 eMIOS and 11 LINFlex1 writes separately. | Confirm silicon response, verify exception and reset timing and establish the physical slot map and peripheral bridge response. |
| DMA and I²C | [Scheduled DMA, 16 channels, four master ports](dma.md), external fixtures, actual descriptor and interrupt state. | Physical endpoint identification, scatter/gather, contention and preemption. |
| Memory | Raw slots, guest-executed SRAM, serial EEPROM, idle code flash controller status and clearing of error flags. | Flash erase and write timing, ECC, persistence across processes and snapshot/replay of in-flight operations. |
| Display | [Programmed clock and raster](display.md), descriptor and palette latch, timing IRQs, synthetic color bars and firmware scanout. Five reference screens matched the earlier model. | Physical reference measurements and uncommon DCU modes. |
| CAN | Two [timed virtual buses](can.md), standard and extended frames, independent masks, lock and overrun behavior, arbitration and six interrupt groups per controller. | Wire capture, ACK errors, fault states, automatic retry, physical transceiver and receive FIFO. |
| Motors and lamps | Signed dual-bridge duty pairs loaded on PWM overflow, timed stall detection, routed pins, GT and GT350 faces. | Inertia, backlash, electrical loads, moving-rotor feedback and printed dial calibration. |
| Serial | [FT-style ELM and DVI subset](adapter.md), local PTY, actual virtual wire traffic. | No USB enumeration, electrical interface or guarantee of client compatibility. |
| Desktop | Native Mac UI, profile handling, wheel controls, module inputs, virtual CAN monitor, pause, instruction step and in-memory checkpoints. | No claim of diagnostic, programming or recovery compatibility. |

## Sources and interpretation

- [NXP VLE Programming Environments Manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf) for instruction encodings and bit operations. The implementation covers a subset and also uses the earlier local emulator as a comparison.
- [NXP PXD10 reference manual](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf) for the provisional MPC5606S-family model. See [ADC timing and modes, chapter 5](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=125), [clock generation, chapter 8](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=204), [interrupt vectors, table 21-10](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=765), [mode entry, chapter 25](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=918), [PIT, chapter 27](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=983) and [STM, chapter 39](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1232). The reference manual is preliminary. Exact device and board wiring need confirmation.
- [MPC5606S data sheet, PLL characteristics](https://www.nxp.com/docs/en/data-sheet/MPC5606S.pdf#page=90). The 200 µs figure is for a stable 16 MHz input under the specified conditions. Using it as an estimated delay for this model's assumed 4 MHz crystal is an extrapolation. Neither value has been measured on this IPC.
- [Microchip 93xx86 serial EEPROM reference](https://ww1.microchip.com/downloads/aemDocuments/documents/MPD/ProductDocuments/DataSheets/93AA86X-93LC86X-93C86X-16-Kbit-Microwire-Compatible-Serial-EEPROM-Data%2BSheet.pdf) for the assumed x16 Microwire behavior. Actual board timing and fitted part remain unverified.

Timing or results inferred from the prior simulator need independent physical validation before they can be treated as hardware measurements.
