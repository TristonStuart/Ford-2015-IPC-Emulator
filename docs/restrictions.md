# Limitations and implementation decisions

These IDs occur in source. Use a repository search for the ID to find every relevant implementation site. The workspace test checks that each marker has a matching entry here and vice versa. It cannot detect an assumption somebody forgot to label.

- **RESTRICTION** is an intentional host rule. **OMISSION** is a deliberate decision to leave out a feature. State its origin and what it makes impossible to verify.
- **UNIMPLEMENTED** marks missing coverage. **MODEL** marks an implemented simplification. **ASSUMPTION** marks a provisional fact or parameter.
- **OBSERVER** describes an interpretation made outside the hardware. No observer can tell the processor which branch to take.

## Host and input rules

| Marker | Owner and consequence |
| --- | --- |
| [RESTRICTION INPUT-01] | `images/vbf.rs`, `images/image_set.rs` and `full_emulator/load.rs`. The local importer limits VBFs to 20 MiB, 64 KiB headers, 256 contiguous decoded records, supported FR33 slots and checksums. Raw slots require the indicated lengths. As-Built input is limited to 2 MB. A refusal happens before execution. The loader preserves damaged raw reset vectors. No claim about physical firmware acceptance follows from an import error. |
| [OBSERVER LCD-02] | `display/lib.rs`, `full_emulator/bench.rs`. The optional capture criterion requires a rendered layer and at least one percent non-background pixels. Hardware color bars alone never count. It never determines bus eligibility, an ECU reply or a firmware verdict. Runs can continue through a black LCD. |
| [OBSERVER DBG-01] | `full_emulator/session/mod.rs`, `session/controls.rs`. Session history accepts 0–4096 recent PC positions to bound the interactive reply size. Larger requests are rejected. This is a host transport choice. The CLI outside session mode and the debugger package accept a caller-selected depth. A stop is a one-shot host pause at an instruction boundary. |
| [OBSERVER REGION-01] | `full_emulator/regions.rs`, `debugger/regions.rs`. Classify attempted instruction starts by address only. Entry counts are transitions between ranges, including first use. The current region in the Mac monitor is the next PC. No inference about image validity or routine identity is used in execution. |
| [OBSERVER OBS-01] | `debugger/symbols.rs`. Optional reference names apply to first visits on the AJ image set. They may be wrong for a different revision. Neither the PBL nor the application is selected by an observed PC. |
| [ASSUMPTION HOST-01] | `full_emulator/main.rs`. Scripted taps hold for 160 ms followed by 220 ms for vertical directions or 320 ms otherwise. These are host input choices. The CLI budget ends an observation, not a guest timeout. |
| [OBSERVER HOST-02] | `macos/Workbench.swift`. The interactive host shows up to 160 recent matches from a 1,200-row rolling view. It refreshes the trace in batches. The device path does not consult that list. Use `--can-report` to capture every completed frame. |
| [MODEL HOST-03] | `macos/Workbench.swift`. The desktop scheduler limits catch-up to 125 ms of host elapsed time per slice. A long UI stall can slow effective time. It never drops guest instructions or advances a stopped CPU to match a host deadline. While inspecting registers, the UI refreshes at 8 Hz and serial handling continues on every slice. |

## Hardware and environmental assumptions

| Marker | Owner and consequence |
| --- | --- |
| [MODEL REG-01] | `mpc5606s/mmio.rs`. Strict mode stops on unsupported MMIO. Compatibility records unknown addresses and generally uses storage. Unsupported operations on the typed eMIOS block use zero reads and discarded writes to avoid creating a second, inconsistent channel state. A known address can still have incomplete field semantics. |
| [ASSUMPTION MAP-01] | `mpc5606s/mmio.rs`, `emios/mod.rs` and `linflex.rs`. The explicit Unused slots experiment acknowledges writes to regular absent eMIOS registers and the absent LINFlex1 filter bank. It records each write without allocating storage. Reads, malformed access widths, reserved holes, active modes and all other unknown operations keep strict behavior. This is a device-map hypothesis. It contradicts the generic eMIOS transfer-error description. Use strict mode to study that error. |
| [MODEL BUS-01] | `mpc5606s/mmio.rs` and `e200/bus.rs`. The provisional eMIOS map reports a transfer error to the processor in strict mode. The map and the propagation of this error to the core are unverified on the physical board. |
| [MODEL CPU-02] | `e200/exceptions.rs`. Treat a peripheral transfer error as precise, save the issuing PC and model IVOR1/2/3 with the reset debug-enable policy. Use the matching bus syndrome bit for the access type. Speculative accesses, imprecise stores and exact entry latency remain open. A vectored attempt costs one instruction slot and does not retire. |
| [MODEL CPU-03] | `e200/processor.rs` and `exceptions.rs`. The isolated core latches checkstop and ceases execution until reset. On FR33 the reset controller consumes the event. |
| [MODEL RESET-03] | `mpc5606s/reset.rs` and `ipc_core/machine.rs`. Checkstop normally causes a functional reset with F_CHKSTOP set. RGM_FERD models only the checkstop disable bit and byte write-once behavior. Disabled reset leaves the core stopped. SAFE/IRQ alternatives, reset propagation delay and other disable sources are pending. |
| [UNIMPLEMENTED BUS-03] | `mpc5606s/mmio.rs`. A split word can issue a three-lane transfer. RAM and flash reads support it. Three-lane peripheral accesses lack a byte-strobe model. Strict and Unused slots stop on these operations. Compatibility logs them and uses storage. Split transfers occur in order within one CPU slot. |
| [MODEL BUS-02] | `mpc5606s/mmio.rs`. Explicit compatibility mode continues after an eMIOS transfer error with zero for reads and discarded writes. This host approximation permits observation beyond a disputed register map. The MMIO report counts every such access separately as `transfer_error`. See the [startup discrepancy](emios.md#why-strict-mode-restarts). |
| [UNIMPLEMENTED CPU-01] | `e200/processor.rs`. Instructions outside the supported subset, undefined division and unhandled bus faults stop with an error. Guest exception delivery for these cases remains incomplete. Earlier writes in a multiple transfer may have occurred. |

### Clock and mode entry

| Marker | Owner and consequence |
| --- | --- |
| [ASSUMPTION CLOCK-01] | `ipc_core/machine.rs`. Each instruction costs four cycles of the selected system clock. The machine timeline uses 64 million reference ticks per second. No instruction-specific costs, pipeline or flash wait states. |
| [ASSUMPTION CLOCK-02] | `mpc5606s/clocks.rs`. External crystal provisionally 4 MHz, estimated PLL acquisition 200 µs for both PLLs. The board frequency is inferred from a programmed ratio and the expected system rate. Override either parameter. Zero crystal frequency models an absent source. The CLI accepts experimental rates without validating silicon ratings. |
| [MODEL CLOCK-03] | `mpc5606s/clocks.rs`. Nominal frequencies, ideal oscillator startup, selected divider and clock monitor register fields. No jitter, spread spectrum, monitor failure events, continuous lock tracking or complete electrical range checks. Reprogramming an active source may require a new mode request before the calculated rate changes. |
| [MODEL CLOCK-04] | `mpc5606s/mode_entry.rs` and `clocks.rs`. Use one reference tick for the source switch. When selected, progressive switching counts 8, 16 and 32 raw PLL output periods at successive division stages. Discard fractional phase on frequency changes. Instructions crossing a change use their starting rate. A host trace can miss a short stage. |
| [UNIMPLEMENTED MODE-01] | `mpc5606s/mode_entry.rs`. Start at DRUN, with no prior on-chip boot ROM or analog power sequence. Model reset, DRUN and RUN0–3. Enabled but unsupported mode requests such as sleep reach the register coverage handler. There is no successful low-power exit sequence. |
| [MODEL MODE-02] | `mpc5606s/mode_entry.rs`, `gates.rs`. Run transitions apply the selected peripheral clock policies. DRUN and RUN0–3 are modeled. Wake logic, SIUL pad level changes, direct graphics reads, watchdog and STM have separate timing. Full low-power transitions, debug-freeze and CMU monitoring are incomplete. |
| [ASSUMPTION MODE-03] | `mpc5606s/gates.rs`. A change of gate freezes local cycle progress at mode completion. No stop acknowledgement latency. Register writes remain visible to the guest and can stage work while gated. RTC and QuadSPI command clocks also pause. The isolated peripheral constructor can explicitly preload a DRUN policy. Normal board reset starts with the documented zero mask. |

### Reset, interrupts and timers

| Marker | Owner and consequence |
| --- | --- |
| [ASSUMPTION RESET-01] | `ipc_core/fr33/memory_map.rs`. Modeled resets retain 8 KiB of SRAM, restart peripherals and retain the external chip. Application-only mode restarts at the selected application entry. Exact retention domains remain unverified. |
| [ASSUMPTION RESET-02] | `mpc5606s/reset.rs`. Use software reset status for the host reset button. Guest-visible functional and destructive causes have separate sticky flags for software, power-on and watchdog events. The host tracks the actual reason separately. Other reset sources remain open. |
| [ASSUMPTION SWT-01] | `mpc5606s/watchdog.rs`. Shadow configuration is missing. Start with watchdog enable clear. Nominal 128 kHz and immediate synchronization are provisional. A firmware-configured timer can still expire. |
| [UNIMPLEMENTED SWT-02] | `mpc5606s/watchdog.rs`. Partial writes stop as unsupported. Debug freeze and low-power interactions remain incomplete. An interrupt-first timeout is modeled separately from the following reset. |
| [MODEL INTC-01] | `mpc5606s/interrupts.rs` and `e200/processor.rs`. Arbitrate by priority then lowest vector at instruction boundaries. Software vectors acknowledge on guest IACK read. Level sources remain pending until their device deasserts the line. No exception latency or hardware stack overflow model. |
| [MODEL PIT-01] | `mpc5606s/timers.rs`. Four periodic timers running on system clock edges, with a period of LDVAL + 1. Module disable freezes residual cycles. Trigger outputs, debugger freeze, and clock synchronization delays remain open. |
| [MODEL STM-01] | `mpc5606s/stm.rs`. Compare on increment, including rollover. A target equal to the current count waits one wrap. Counter writes and changes to enable or prescale restart the prescaler. Debug freeze is stored only. |

### Pins, wake and analog inputs

| Marker | Owner and consequence |
| --- | --- |
| [MODEL GPIO-01] | `mpc5606s/gpio.rs`. Shared 133-pad profile, common pin configuration mask, output-enable check and coherent individual, parallel and masked latches. Exact package, pad-specific mux rules, pull resistors and external electrical loading are unverified. |
| [ASSUMPTION GPIO-02] | `mpc5606s/gpio.rs`. External edges update the input latch and eligible interrupt flags immediately. No filter delay or bounce model. |
| [MODEL WK-01] | `mpc5606s/wakeup.rs`. Assume all 19 mapped external sources exist. Wake requests and interrupts have separate masks. Filter and pull configuration has no electrical effect. |
| [UNIMPLEMENTED WK-02] | `mpc5606s/wakeup.rs`. NMI status and overrun can latch. NMI exception delivery, RTC and periodic internal wake sources and CPU sleep exit are pending. |
| [MODEL ADC-01] | `mpc5606s/adc.rs`. Internal software-started one-shot and scan chains, data validity and overwrite handling. Combine conversion and end-of-chain requests on one line using channel and global masks. Power-down entry waits for a running chain. Exit delay and analog error flags remain open. |
| [ASSUMPTION ADC-02] | `mpc5606s/adc.rs`. Sample ideal 10-bit inputs in ascending order at the end of the sample interval. Derive timing from the programmed sample and comparison fields and direct or half system rate. Round the sample point up to a system edge. No analog settling, noise, voltage offset correction or pin loading. |
| [UNIMPLEMENTED ADC-03] | `mpc5606s/adc.rs`. Internal channels 32–41 and 43–48 only. Inactive configuration can be initialized. Enabling external, injected or hardware-triggered conversions, ADC DMA or threshold actions reaches the coverage handler. Invalid timing settings and unsupported writes also use that path. |

### PWM and sound

| Marker | Owner and consequence |
| --- | --- |
| [UNIMPLEMENTED EMIOS-01] | `mpc5606s/emios/channel.rs`. Only GPIO and OPWFMB (0x58, 0x5A) have execution models. Shared counter modes, capture, other compare modes, input filtering, output disable feedback and DMA request generation are unsupported. Active channel configuration and buffered writes require valid periods above one. Unsupported settings, subword accesses and unsupported alternate-register operations reach the coverage handler. Debug freeze and server functions remain open. |
| [ASSUMPTION EMIOS-02] | `mpc5606s/emios/mod.rs`. Use the manual's two implemented channel ranges. Also assume the optional B and CNT registers are absent on channels 9–15 of module 0. This latter assumption accounts for 14 of 206 transfer errors on the local AJ initialization path. Verify fitted silicon and reset behavior. |
| [MODEL EMIOS-03] | `mpc5606s/emios/mod.rs` and `clocks.rs`. Whole-Hz parent rate, rational division, independent bank clocks. Treat GTBE as the local time-base enable. Clock rate and gate changes restart fractional phase. Round the synchronous output and flag delay up to a reference tick. Cross-module prescaler synchronization remains unverified. |
| [MODEL EMIOS-04] | `mpc5606s/emios/pins.rs` and `emios/mod.rs`. Provisional pad map from the family reference. Input changes and mux selection take effect immediately. No external loads, propagation delay, analog feedback or package-specific unbonded pad model. |
| [MODEL EMIOS-05] | `mpc5606s/emios/channel.rs`. Initial zero count increments to one. Natural matches on leaving a compare value update the output after one modeled system cycle. A forced B strobe immediately restarts at one and transfers enabled buffers, taking priority over A if both are written. Verify startup, simultaneous strobe and match timing on hardware. |
| [MODEL SGL-01] | `mpc5606s/sgl.rs`. Mux and combine digital levels before the analog filter. Simultaneous events resolve once per reference tick. No amplifier, speaker response or host playback. |
| [ASSUMPTION SGL-02] | `mpc5606s/sgl.rs`. Latch counter reloads on activation following a control change. Treat a zero duration as immediate completion and omit zero-length gate phases. The control edge delay and divider phase require hardware checks. |

### Storage, display and vehicle

| Marker | Owner and consequence |
| --- | --- |
| [MODEL FLASH-01] | `mpc5606s/flash.rs`. Idle status and clearable error flags on two code flash arrays. No ECC generation, access latency or successful programming model. Flash commands reach the coverage handler. See MEM-02. |
| [ASSUMPTION MEM-01] | `ipc_core/fr33/memory_map.rs`. Absent flash and a short DATA tail read erased. Cold RAM and graphics storage start at zero. These bytes are not measurements. |
| [MODEL MEM-03] | `ipc_core/fr33/memory_map.rs`. The optional 8 KiB boot ROM or full 16 KiB window is read-only. Unprovided bytes cause MissingImage, even under compatibility. There is no guessed mirror, internal ROM boot sequence or automatic selection of this memory as the reset entry. |
| [UNIMPLEMENTED MEM-02] | `ipc_core/fr33/memory_map.rs`. Flash region stores stop at the bus boundary. Erase/program controller effects and persistence are incomplete, so flash-update or interrupted-update outcomes cannot be validated. |
| [MODEL QSPI-01] | `ipc_core/fr33/memory_map.rs`. CPU, display and DMA reads of the mapped graphics image have no serial wait states or burst-cache effects. Explicit instruction-code reads use a separate timed buffer backed by those same immutable bytes. |
| [ASSUMPTION QSPI-02] | `mpc5606s/quadspi.rs`. Assume the Winbond profile's second status register has its quad-enable bit set. No part identification or status measurement was supplied. Command time is calculated from nominal clock and bit count. |
| [UNIMPLEMENTED QSPI-03] | `mpc5606s/quadspi.rs`. Single-buffer status and read commands up to the 60-byte receive buffer. Streaming beyond the buffer, unknown opcodes, serial flash writes and erase operations have no success model. |
| [MODEL SPI-01] | `mpc5606s/spi.rs`. Master transfers model FIFO progression, completion interrupts, overrun and the configured baud rate. Chip selects and intra-frame delays are approximate. Unconnected input defaults to high. No external response is inferred from the transmitted data. |
| [MODEL CAN-07] | `mpc5606s/can_sampler.rs`. Samples use ideal serialized bits at a nominal 16 MHz IRC source and return recessive levels after EOF. No electrical noise or wake-up latency. A single virtual wire can feed several alternative sensor pins. |
| [ASSUMPTION RTC-01] | `mpc5606s/rtc.rs`. Nominal clock rates, ideal latching, two early synchronization cycles for the periodic interrupt. No clock-domain read skew, retention across warm reset, privilege checks or sleep exit. |
| [MODEL SEG-01] | `mpc5606s/lcd.rs`. System clock, gated segment RAM and frame-complete timing. Alternate oscillators, electrode voltages, remapping and the physical glass are outside this model. The color display is separate. |
| [UNIMPLEMENTED LIN-01] | `mpc5606s/linflex.rs`. Control and filter registers with sleep, initialization and idle states. Transmitter scheduling, external UART data and header generation are pending. LINFlex1 filter accesses remain unsupported except for the explicit MAP-01 write experiment. |
| [MODEL LIN-02] | `mpc5606s/linflex.rs`. Slave input helper expects a complete valid LIN frame. No parity/CRC fault simulation or baud recovery. No LIN module is synthesized automatically. |
| [ASSUMPTION EEPROM-01] | `ipc_core/fr33/eeprom.rs`. A chip write or erase takes two modeled milliseconds by default. The [cycle overrides](eeprom.md) apply to future operations. Explicit file copies include committed state only. A controller reset does not remove power from the chip. Wear, power interruption and torn writes remain unmodeled. |
| [MODEL INPUT-02] | `images/forscan.rs`. Only six option blocks come from As-Built. Other words are erased. This input cannot reproduce a real complete chip. |
| [ASSUMPTION PIN-01] | `ipc_core/fr33/mod.rs`. Provisional idle pins, power sense and analog levels including mid-level fuel senders. GPIO 28 selects the assumed level on channel 37. These are external stimuli, independent of EEPROM presence. The guest must perform a conversion to obtain a reading. |
| [ASSUMPTION DMA-02] | `mpc5606s/dma.rs`. Six system cycles to the first memory beat, then one cycle per memory data phase, two extra for peripheral reads, three extra for peripheral writes and three for completion. Exact contention, burst timing and wait states need verification. |
| [UNIMPLEMENTED DMA-03] | `mpc5606s/dma.rs`. Scatter/gather, channel preemption, cancellation commands and periodically triggered DMAMUX sources are incomplete. Enabled mux routes cover I²C, SPI requests and always-on sources. QuadSPI serial-flash DMA remains incomplete. Unsupported mux settings, cancellation and scatter/gather controls go through coverage reporting. |
| [MODEL DMA-04] | `ipc_core/fr33/mod.rs`. Bus work is applied on instruction boundaries, without a crossbar stall penalty on the CPU. Fixed and rotating arbitration occur between minor loops. Simultaneous bus masters, partial faults and descriptor writes while active may differ from silicon. |
| [ASSUMPTION I2C-01] | `mpc5606s/i2c.rs`. No slave by default. Optional explicitly attached byte-indexed fixtures model acknowledgement and data only. Actual I²C parts and their side effects are unknown. |
| [MODEL I2C-02] | `mpc5606s/i2c.rs`. Four byte-wide masters, nine clocks per byte at the programmed divider, nominal system clock for peripheral set 1. No clock stretching, arbitration competition, external masters, analog transitions or exact start/stop hold intervals. |
| [ASSUMPTION LCD-01] | `mpc5606s/dcu.rs`. Timing uses AC0, DIV_RATIO, dimensions and porches. Assume internal VSYNC phase at enable, timing updates at the frame boundary, a one-line minimum for zero porches, LS_BF_VS relative to blanking and DMA completion at the start of the last active line. Frame memory is sampled together then. No bus contention model. |
| [MODEL LCD-04] | `mpc5606s/dcu.rs` and `dcu/registers.rs`. Partial DCU. Descriptor and palette values lock at PROG_END, but guest CLUT reads remain available. External PDI timing, CLUT test mode, FIFO events and runtime signature calculation are absent. Some fields retain storage only. DCU reset preserves memory and hard-locked soft locks. See [scanout](display.md). |
| [MODEL LCD-03] | `display/compositor.rs`. Sixteen layer descriptors, indexed and direct colors, two tile sources, alpha, luminance, hardware cursor, gamma and inversion. The field range is 4080 × 1023. Invalid, clipped-out or unavailable layers are counted as skipped. The panel’s physical limits are unverified. |
| [ASSUMPTION LCD-05] | `display/blend.rs`, `compositor.rs`, `panel.rs` and `mpc5606s/dcu/validation.rs`. Alpha endpoints bypass rounding, intermediate blends shift the sum and add one. Assume low packed pixels first, signed layer positions, controller blink starting on, gamma after cursor and inversion after gamma. Off-panel cursor geometry suppresses the cursor. See [pixel tests](display.md). |
| [ASSUMPTION MOTOR-01] | `mpc5606s/stepper.rs`. Blanking and integration have programmed deadlines and interrupt flags. The back-EMF accumulator assumes a stopped shaft during a measurement. Moving-rotor back EMF and analog noise remain open. |
| [MODEL MOTOR-02] | `mpc5606s/motor.rs`. Observe each enabled dual bridge coil vector using its signed duty ratio. Unwrap the shorter electrical turn and count 512 units per full electrical revolution. A lower mechanical stop limits reverse travel. No shaft inertia, missed steps or upper hard stop. |
| [MODEL MOTOR-03] | `mpc5606s/motor.rs`. Model the first peripheral clock set at system rate. Transfer an armed pair on PWM overflow. Exact pin current, subcycle alignment, other bridge modes and dither remain incomplete. |
| [UNIMPLEMENTED MOTOR-04] | `mpc5606s/motor.rs`. The short-circuit registers accept configuration and flag clearing. No simulated electrical short. |
| [ASSUMPTION LAMP-01] | `ipc_core/fr33/outputs.rs`. The indicator and gear lamp mapping and the low-active airbag output come from observations on the development profile. Pad output enable is required. A different board may route different pins. |
| [ASSUMPTION DIAL-01] | `full_emulator/macos/Cluster.swift`. The artwork uses provisional full travels of 40,922 on the tachometer and 41,082 on the speedometer, 15,607 on coolant and 15,945 on fuel. Subtract 256 units on the large dials for the observed resting position. Switching to GT350 changes the printed scale only. No vehicle input is used to set an angle. |
| [UNIMPLEMENTED CAN-01] | `can/frame.rs`. Classic 11-bit and 29-bit identifiers, data and remote frames, DLC 0–8. FD and higher DLC encodings are pending. |
| [MODEL CAN-02] | `mpc5606s/flexcan.rs`. Two devices with register-level timing and shared mailbox interrupts. Freeze and soft reset acknowledge immediately. Configuration writes are accepted without full freeze-mode or privilege enforcement. Timer writes take effect immediately. Mailbox move-in is at EOF and omits the intermediate BUSY state. Remote automatic replies and late TX abort races are incomplete. |
| [MODEL CAN-03] | `mpc5606s/flexcan.rs`. A reference tick gathers contenders. Unless peer ACK is explicitly suppressed, the controller expects a dominant ACK when rates match. Local rate mismatch is modeled as a missed ACK. External nodes still complete their own frames. No noise, competing error flags or bus-off from bit errors. |
| [ASSUMPTION CAN-08] | `mpc5606s/flexcan/errors.rs`. The ACK setting is sampled per attempt at SOF. ECR freeze writes apply immediately. On successful reception with a passive receive count, 127 is the chosen recovery value. ESR.IDLE follows transfer occupancy. The electrical line state and every type of fault have not been modeled. |
| [MODEL CAN-04] | `can/wire.rs`. Arbitration uses an ordered frame queue. Simultaneous equal arbitration fields use enqueue order, including differing payloads. Collision errors and transceiver delay remain unmodeled. |
| [ASSUMPTION CAN-05] | `mpc5606s/flexcan.rs`. Both controllers reset disabled with zero mailbox and individual-mask RAM. Both virtual wires default to 500 kbit/s. The parked vehicle sends on CAN1 only. Board reset clears queued traffic and peripheral counters. |
| [MODEL CAN-06] | `mpc5606s/flexcan/fifo.rs`. Six entries and IDAM A–D. Assumes immediate head exposure on the available-flag clear, sticky warning on reaching four entries, stale data when empty and queue discard on FEN changes. Overflow means a lost FIFO match with no other receiving mailbox. A MAXMB below seven with FIFO enabled is inactive. |
| [ASSUMPTION VEH-01] | `vehicle`. Scheduled normal-operation frames are inferred from the development baseline, including the acknowledged park aid state. The runtime never reads IDs from a loaded EXE to decide what a simulated sender should do. |
| [ASSUMPTION VEH-02] | `vehicle/network.rs`. Distance and consumption use provisional rolling PCM counter scales and omit idle burn. The cluster consumes these frames and maintains its own trip state. |
| [ASSUMPTION VEH-03] | `vehicle/network.rs`. BCM pressure warnings use 165/180 kPa hysteresis. The indicator flashes in 360 ms half cycles. The optional incomplete readiness input requests a flash phase after 17.9 seconds for eight nominal cycles. These are external vehicle assumptions. |

### Virtual adapter

| Marker | Owner and consequence |
| --- | --- |
| [MODEL FT-01] | `obdx_ft/transport.rs`. Classic normal-addressing ISO-TP with 12-bit lengths, one active transmit chain and a one-second reassembly deadline. The millisecond scheduler rounds short separation times up. Unsupported addresses or interrupted transfers can time out. Raw mode operates on individual frames. |
| [MODEL FT-02] | `obdx_ft/elm.rs`. Default ELM reply routing uses the physical offset, functional range or normal fixed address pairing. A client can set its own receive identifier. The first matching response completes a text query. Busy text queries receive BUS BUSY. Adapter voltage and identity are illustrative. |
| [RESTRICTION FT-03] | `obdx_ft/elm.rs`. A host memory bound discards an unterminated text line above 16 KiB through the next carriage return and sends a question mark. This is unrelated to firmware request lengths. |
| [MODEL FT-04] | `obdx_ft/dvi.rs`. Client-configured PASS/FLOW and BLOCK filters govern the DVI receive stream. BLOCK takes precedence. With no enabled positive filter the adapter can receive all matching-rate data frames. |
| [UNIMPLEMENTED FT-05] | `obdx_ft/dvi.rs`. Binary commands are a subset. Network output supports 08/09 data packets. Newer 06 metadata, received remote frames, many transport options and arbitrary rates are pending. Unsupported commands receive local errors. |
| [MODEL FT-06] | `full_emulator/bench.rs`. The virtual adapter only queues frames at a matching wire rate. Count mismatches separately. No error waveforms. The board, transport and response deadlines use virtual time. |
| [RESTRICTION PTY-01] | `macos/VirtualSerial.swift`. The Mac host closes a slow client when its pending serial output would exceed 64 KiB. No device-buffer size is implied. |
| [RESTRICTION PTY-02] | `macos/VirtualSerial.swift`. The host closes a terminal with echo or canonical processing enabled to avoid feeding replies back as new commands. Configure the client for raw mode. |
| [RESTRICTION PTY-03] | `macos/VirtualSerial.swift`. A single local discovery record is shared with earlier FR33 clients. A second live publisher is declined to avoid replacing the current port. There is no physical USB enumeration. |

## Introducing a new constraint

Use a stable ID and the correct classification at the code that implements the decision. Document the affected path, its origin, trigger, observable output and what a developer cannot conclude. If an entire feature is deliberately left out, include a scoped design note near the owner. An unfinished component is a coverage item. A diagnostic tool reporting an inconclusive result should identify the layer where observation stopped.
