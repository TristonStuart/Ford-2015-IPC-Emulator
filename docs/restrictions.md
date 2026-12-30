# Limitations and implementation decisions

These IDs occur in source. Use a repository search for the ID to find every relevant implementation site. The workspace test checks that each marker has a matching entry here and vice versa. It cannot detect an assumption somebody forgot to label.

- **RESTRICTION** is an intentional host rule. **OMISSION** is a deliberate decision to leave out a feature. State its origin and what it makes impossible to verify.
- **UNIMPLEMENTED** marks missing coverage. **MODEL** marks an implemented simplification. **ASSUMPTION** marks a provisional fact or parameter.
- **OBSERVER** describes an interpretation made outside the hardware. No observer can tell the processor which branch to take.

## Host and input rules

| Marker | Owner and consequence |
| --- | --- |
| [RESTRICTION INPUT-01] | `images/vbf.rs`, `images/image_set.rs` and `full_emulator/load.rs`. The local importer limits VBFs to 20 MiB, 64 KiB headers, 256 contiguous decoded records, supported FR33 slots and checksums. Raw slots require the indicated lengths. As-Built input is limited to 2 MB. A refusal happens before execution. The loader preserves damaged raw reset vectors. No claim about physical firmware acceptance follows from an import error. |
| [RESTRICTION DMA-01] | `mpc5606s/dma.rs` and `ipc_core/fr33/mod.rs`. The host limits an immediate DMA operation to 16 MiB, rejects zero or incompatible counts and disallows nested descriptor starts. This bounds host work. An unsupported descriptor stops the experiment. |
| [OBSERVER LCD-02] | `display/lib.rs`, `full_emulator/bench.rs`. The optional capture criterion is one percent non-background pixels. It never determines bus eligibility, an ECU reply or a firmware verdict. Runs can continue through a black LCD. |
| [OBSERVER OBS-01] | `debugger/symbols.rs`. Optional reference names apply to first visits on the AJ image set. They may be wrong for a different revision. Neither the PBL nor the application is selected by an observed PC. |
| [ASSUMPTION HOST-01] | `full_emulator/main.rs`. Scripted taps hold for 160 ms followed by 220 ms for vertical directions or 320 ms otherwise. These are host input choices. The CLI budget ends an observation, not a guest timeout. |

## Hardware and environmental assumptions

| Marker | Owner and consequence |
| --- | --- |
| [MODEL REG-01] | `mpc5606s/lib.rs`. Strict mode stops on an access outside the modeled register ranges. Compatibility mode records each fallback and uses a storage model. A known address range can still have incomplete field semantics. The CSV counts unmodeled addresses, not every approximate operation. |
| [UNIMPLEMENTED CPU-01] | `e200/processor.rs`. Instructions outside the supported subset, undefined division and unhandled bus faults stop with an error. Guest exception delivery for these cases remains incomplete. Earlier writes in a multiple transfer may have occurred. |
| [ASSUMPTION CLOCK-01] | `ipc_core/machine.rs` and `mpc5606s/lib.rs`. Fixed 64 MHz, four cycles per instruction. Mode transitions and lock responses complete without a calibrated delay. Virtual performance ratios depend on these assumptions. |
| [ASSUMPTION RESET-01] | `ipc_core/fr33/memory_map.rs` and `mpc5606s/lib.rs`. Modeled resets retain 8 KiB of SRAM, restart peripherals and retain the external chip. The same provisional hardware status latch is used for each cause. The host separately reports the detected cause. Application-only mode restarts at the selected application entry. |
| [ASSUMPTION SWT-01] | `mpc5606s/watchdog.rs`. Shadow configuration is missing. Start with watchdog enable clear. Nominal 128 kHz and immediate synchronization are provisional. A firmware-configured timer can still expire. |
| [UNIMPLEMENTED SWT-02] | `mpc5606s/watchdog.rs`. Interrupt-first mode and partial service writes stop as unsupported. Debug freeze and low-power mode transitions are missing. |
| [ASSUMPTION MEM-01] | `ipc_core/fr33/memory_map.rs`. Absent flash and a short DATA tail read erased. Cold RAM and graphics storage start at zero. These bytes are not measurements. |
| [UNIMPLEMENTED MEM-02] | `ipc_core/fr33/memory_map.rs`. Flash region stores stop at the bus boundary. Erase/program controller effects and persistence are incomplete, so flash-update or interrupted-update outcomes cannot be validated. |
| [MODEL QSPI-01] | `mpc5606s/lib.rs` and `ipc_core/fr33/mod.rs`. Fixed external flash identification value, immediate completion for the observed operation and direct mapped DATA reads. Serial bus timing and device variations are incomplete. |
| [ASSUMPTION EEPROM-01] | `ipc_core/fr33/eeprom.rs`. A complete chip write or erase takes two modeled milliseconds. A controller reset does not remove power from the chip. Wear, power interruption and torn writes remain unmodeled. |
| [MODEL INPUT-02] | `images/forscan.rs`. Only six option blocks come from As-Built. Other words are erased. This input cannot reproduce a real complete chip. |
| [ASSUMPTION PIN-01] | `ipc_core/fr33/mod.rs`. Provisional idle pins, power sense and ADC readings including mid-level fuel senders. The same values apply regardless of EEPROM presence. |
| [MODEL DMA-02] | `ipc_core/fr33/mod.rs`. DMA is synchronous. It cannot reproduce all interleavings with CPU and peripheral activity. |
| [ASSUMPTION LCD-01] | `mpc5606s/dcu.rs`. Two phases per nominal 60 Hz scan. The host samples the buffer before the next instruction. |
| [MODEL LCD-03] | `display/compositor.rs`. Selected palettes, RGB and alpha modes only. 16 layers up to 1024 × 512. Unsupported or out-of-bounds layers are skipped and counted. Rare blends and rounding need verification. |
| [ASSUMPTION MOTOR-01] | `mpc5606s/stepper.rs`. Provisional stationary response to stall-detection pulses. No analog mechanics or printed dials in this milestone. |
| [UNIMPLEMENTED CAN-01] | `can/frame.rs`. Standard 11-bit data frames up to eight bytes. Extended, remote and FD frames are pending. |
| [MODEL CAN-02] | `mpc5606s/flexcan.rs`. One modeled controller, standard receive mailboxes, interrupt masks and timer readback. The simplified match uses individual masks for interrupt-driven buffers and exact IDs for polled ones. FIFO, complete locking and overrun semantics remain open. |
| [MODEL CAN-03] | `mpc5606s/flexcan.rs`. TX completion assumes a nominal 500 kbit/s estimate. There is no wire arbitration, physical ACK failure, bus-off or retry model yet. No hardware endpoint exists. |
| [ASSUMPTION VEH-01] | `vehicle`. Scheduled normal-operation frames are inferred from the development baseline, including the acknowledged park aid state. The runtime never reads IDs from a loaded EXE to decide what a simulated sender should do. |
| [UNIMPLEMENTED VEH-02] | `vehicle/pcm.rs`. Trip and consumption samples remain stationary. Changing speed does not yet model a complete trip. |

## Introducing a new constraint

Use a stable ID and the correct classification at the code that implements the decision. Document the affected path, its origin, trigger, observable output and what a developer cannot conclude. If an entire feature is deliberately left out, include a scoped design note near the owner. An unfinished component is a coverage item. A diagnostic tool reporting an inconclusive result should identify the layer where observation stopped.
