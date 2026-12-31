# Development log

## 2026-12-31 · Optional GT EEPROM

The [example](../example_assets/2015_mustang_gt/README.md) retains verified GT configuration while excluding private identity, original distance, history and unclassified storage. An emulated drive of randomized duration and firmware-controlled shutdown produced a fixed 4.3 mi starting point. The extra triplicated preference was needed to retain miles and expose MyColor after restart. The first synthetic custom mix differed from the reference. Selecting 1/5/5 through the firmware menu restored the ambient scenario.

Both AJ/RH from reset and application-only AK/RJ in Unused slots mode showed 4.3 mi and two Purple choices on cold boot. The gauges, lighting and ambient scenarios passed 69 checks for each pair. Direct logical file and built-in runs matched in LCD output, CAN events and saved chip bytes. The loader, CLI and Mac controls use the normal logical polarity conversion. The synthetic chip is opt-in, with a pinned release digest. See [SAMPLE-01](restrictions.md#hardware-and-environmental-assumptions).

## 2026-12-30 · Mac installation and Ford calibration lookup

Updated the unpublished 0.1.0-beta.1 candidate to Mac build 3. The [Mac walkthrough](first_run.md#install-the-mac-zip), README, release notes and packaged guide cover the ad-hoc signature, release digest, app-specific first-launch review and when to stop. The gate is outside the emulator. No signing policy, trust setting or security exception changed.

[Ford firmware](../full_emulator/macos/FordFiles.swift) opens the public calibration page on request. The IDs can be copied separately without extensions. The U.S. site showed a region selector and required login for Calibration Files. The post-login catalog and availability were not verified. The emulator does not log in, construct download URLs, upload data, scan Downloads or select a model based on the filenames.

The local AK and RJ ZIPs each held one matching VBF. Application only with Unused slots, the default Fixed timing and LED drivers reached the start prompt and then Main Menu after OK with no EEPROM, As-Built, data flash or PBL input. The private Mac harness exercised both this two-file route and the optional As-Built route. Synthetic checks verified the public URL, both IDs and the copy operation without altering the system clipboard. The packaged guide uses only synthetic screenshots.

## 2026-12-30 · First developer beta candidate

The [first-run guide](first_run.md) and [matrix](compatibility.md) separate file import, application entry and display output. The Mac checks a draft before replacing a live session. Strict remains the default. The [boot observer](restrictions.md#host-and-input-rules) tracks retirement since reset and the current populated display without guessing from filenames. A copied [diagnostic report](reporting.md) uses selected fields only. The [FT notes](adapter.md#high-rate-capture) document the unresolved physical delivery timing.

The [local release rehearsal](releasing.md) prepares source and Mac archives with a common version. The 449 workspace tests passed with Rust 1.88 and stable on Apple Silicon. The Linux ARM64 guest also passed all 449. A Windows release worker passed the LCD scenario under Wine. Native Windows CI remains unverified. The Mac harness covered invalid input, report privacy, PBL-only behavior, Strict reset, application-only ZIP loading, lighting, controls, PTY, standby and wake. Replay matched all 4,310 events in one candidate run. All 16 scenarios passed 360 checks on their reference inputs, with a repeat of the distribution case using both VBF and ZIP.

The primary open questions are still the absent-register response and physical timing. Tests validate observed software behavior under stated assumptions. A separate clean Mac download test, Developer ID signing and notarization are pending for public binary distribution.

## 2026-12-30 · Virtual FT receive framing and flow control

On CAN1 the IPC sent a 27-byte identification response with `10 1B` in its first frame. The old adapter returned a 31-byte DVI body containing only the ID and the payload. The physical FT returned a 33-byte body. Across 126 saved FT traces, 43,641 single-frame records kept all eight CAN data bytes. All 1,443 assembled records retained the first two PCI bytes, including 288 long `09` records. These are observations from saved traces. No physical device was connected during this check.

The [DVI formatter](adapter.md#binary-receive-format) now uses the original CAN frame supplied by [transport](../packages/obdx_ft/src/transport.rs). ELM keeps its own formatting. The virtual adapter also handles finite flow-control blocks, raw receive during automatic transmit, explicit flow addresses, changes of format or filter, and binary reset acknowledgement. No client decoder, guest code, wire mapping or service filter changed. [FT-01, FT-04 and FT-08](restrictions.md#virtual-adapter) record the assumptions.

- The installed worker matched the saved FT Tester Present and identification records byte for byte. The CAN recordings remained identical before and after the change. The existing Swift packet and payload decoders accepted both replies and 13 synthetic payload lengths, including 249, 250 and 4,095.
- The [Mac PTY test](../full_emulator/macos/Tests/SerialCheck.swift) checked the AJ guest's ten serial-related CAN1 frames. Independent replay matched all 4,286 recorded events. The synthetic LCD returned no peer data. The [strict PBL scenario](../example_assets/scenarios/ft-routing.ipc) also verified retained padding, inactive CAN0 and the rate mismatch.
- 445 Rust tests and 360 checks in 16 reference scenarios passed. Two [synthetic adapters](../packages/obdx_ft/tests/framing.rs) exchanged 4,095 bytes with 586 data frames and 37 grants. The exact short/long cutoff and sub-millisecond timing still need hardware measurements. The test data in Git are synthetic.

## 2026-12-30 · Daylight inputs and the FT pins 3/11 path

The old desktop sent a night code at every key-on. The [BCM experiment](lighting.md#day-and-night) demonstrated six white PWM levels at codes 13–18, even with the parking lights on. Zero after a night request could retain the previous RGB drive. The desktop now starts in Auto, normally Day 6, and keeps separate Day and Night levels. The last observed CAN code drives the cabin preview. The actual firmware still controls the LEDs and decides whether the menu is adjustable.

[FT routing](adapter.md#connector-routing) now separates the adapter's pin choice from its configured bit rate. A reference DVI protocol 4 request with preset 6 originally appeared on inactive CAN0. After connecting pins 3/11 to CAN1 in the FR33 host, the supplied PBL and the AJ application both answered Tester Present. Selecting CAN0 explicitly reproduced the missing response. The existing ELM and DVI protocol 2 paths stayed on CAN1. No service-specific routing or synthesized IPC responses were added.

434 Rust tests and 360 checks in 16 reference scenarios passed, including [day/night](../example_assets/scenarios/day-night.ipc) and [adapter routing](../example_assets/scenarios/ft-routing.ipc). The Mac test used a private serial discovery record and observed two CAN1 request/reply pairs from the PTY. An independent replay matched all 4,139 events. Both new scenarios also matched when run from the installed application. The precise physical gateway topology and dusk sensor behavior are still unknown.

## 2026-12-30 · Dial printing, indicator positions and MyColor

Reworked the [two face scales and stencils](lighting.md#printed-scales-and-lamps) using the GT and Shelby references and the GT key-on check. The GT350 band uses diagonal printing from the nominal 8,250 RPM mark to the 9,000 end tick. Exterior and turn lamps have separate stencils. Both overlays still consume the same motor positions and lamp pins.

The [MyColor control](../full_emulator/macos/MyColor.swift) distinguishes the two gauge outputs from the ambient request. The [CAN decoder](../packages/vehicle/src/mycolor.rs) follows successful IPC transmissions. A profile predating both I²C fields now connects the driver pair in the Mac app. The CLI and explicit choices keep their previous behavior. See [LED-06 and COLOR-01/02](restrictions.md) for the timing implications, last-value rule and visual assumptions.

427 Rust tests passed. The [new 37-check scenario](../example_assets/scenarios/ambient.ipc) exercised two independent choices, Low, Off, checkpoint restore, a custom 2/3/4 mix and a tach-only red override. All 14 scenarios passed 294 checks on the selected inputs. The native checks covered both dial faces, seven gauge presets, exterior lamps, both arrows and a saved profile with no lighting choice. An independent CLI replay matched all 3,693 recorded events. With the optional session fields off, a comparison with the previous worker matched setup and 180 driving replies including pixels. GT350 lamp coordinates and the physical lighting response remain unmeasured.

## 2026-12-30 · Blank screen with a responsive PBL

Added a [distribution boot regression](boot_cases.md#distribution-vbf-versus-installed-bytes). With the reference AK/RJ distribution pair, strict runs from the original PBL produced identical captures using both the VBFs and their ZIP containers. In 120 modeled seconds the program retired 1,159,302,266 instructions in PBL flash and 760,467,549 in SRAM. No application fetch, reset or LCD scan was observed. A virtual Tester Present then received a reply. The reason remains unknown. Other firmware can behave differently.

## 2026-12-30 · Sustained-drive performance and reusable comparison client

The [new reading path](performance.md#latest-memory-access-comparison) keeps common checked reads in the host loop and uses normal device dispatch for busy flash. The two 30-second Core drives took 28.05 and 28.28 wall seconds. All three timing modes matched their previous reply stream digests. The [new example](../full_emulator/examples/session_drive.rs) can also compare every header, CAN row and pixel payload directly, using two builds on the same inputs.

424 tests passed, including comparison with regular bus dispatch at every SRAM position and the ends of the program arrays. All 39 first-reset assertions and the two 33-check CAN fault scenarios cover the latest device observations. No new dependency or platform requirement.

## 2026-12-30 · Register-level bus-off and EEPROM comparisons

The [application and PBL scenarios](can.md#bus-off-and-recovery) now check the passive FlexCAN error and reset registers alongside the sent traffic. Each passed 33 checks under Fixed, Core and Board. The PBL latched a software reset and temporarily lost the CAN clock. The AJ application reset FlexCAN while the MCU continued.

[Cross-version replay](eeprom.md) isolated a three-byte change in the private virtual EEPROM to the incoming vehicle trace. With the same inputs, two current drives each retained the 1.4 mile increase after cold boot and produced identical copies. Two color-selection runs restored the same LED settings after a restart. No original file was changed. The meaning of the three bytes is unresolved.

## 2026-12-30 · Read side effects and cached deadlines

[Device reads](dma.md#device-reads-and-the-next-deadline) can now report a required schedule refresh at the actual dispatch site. The board no longer duplicates a list of active addresses. The ADC regression failed on external channel 64 before this change. The peripheral withdrew its grant at tick 104, but the board retained the old tick 112 wake-up. No spurious data beat was observed. Both channel groups now drop the obsolete deadline. The hint also covers I²C data, DSPI pops and reads from an active flash bank.

422 tests passed including the board deadline regression, pending flash and existing DMA tests. Earlier unmodified read callers can continue using the original API.

## 2026-12-30 · PIT-driven ADC and clock boundary ordering

Added [normal conversions started by PIT](sensors.md#timer-starts), with a provisional channel choice and pulse width. The scheduler accounts for the conversion already in flight, the timer and periodic DMA grants at their respective boundaries. A failing [clock gate test](../packages/mpc5606s/tests/gates.rs) exposed an old pulse entering the ADC after its clock was re-enabled. Work before a mode transition now runs under the old device gates.

420 workspace tests passed. Twelve comparisons using six PIT periods and both edge polarities matched fine and coarse host steps. The timing tests also checked low and high levels, continuous scans, a pulse coincident with a conversion result, channels 2 and 3 and the clock-off interval. The original AJ/RH comparisons matched all five reference screens and CAN and PWM reports. Synthetic tests exercise the new trigger route. There is no physical confirmation of the wiring.

## 2026-12-30 · Peripheral inspection on a single step

[Processor → Devices](debugger.md#device-registers) and [session device fields](session.md#device-snapshots) now observe the same 114 values across six groups. A pin is held by the open inspector. CSV retains both ticks and PCs, even when a model reset consumes zero time. The [strict reference script](../example_assets/scenarios/first-reset.ipc) checks clock gates and RGM state on either side of one issued instruction.

414 workspace tests passed. Enabling device observation on the synthetic workload left CPU, event, CAN and display output unchanged. The Mac exported 114 current and 114 pinned values matching the two independent CLI captures. The 39 reset checks passed under each timing profile. This compares two clients using the same board model. It does not validate that model against a physical IPC.

## 2026-12-30 · ADC sequencing and DMA timing

Added [injection, aborts, power-up delay and external selection](sensors.md#conversion-order-and-timing) with independent result tags and mask groups. A regression test caught DMA arbitration starting at the sample instead of the completed result when both phases fell in one host advance. That case used to report tick 28. Coarse and fine advances now both give tick 112.

412 workspace tests passed. The five firmware captures, CAN and PWM reports, paced run and repeated idle comparisons matched the earlier reference. [Eight sequence tests](../packages/mpc5606s/tests/adc_sequences.rs) exercise paths not established by normal startup. The external mux, board wiring and mask-specific defects still need physical evidence.

## 2026-12-30 · Analog watchdogs

The ADC now evaluates [four guest-programmed threshold monitors](sensors.md#analog-watchdogs) on actual conversion completion. The watchdog and end-of-conversion vectors can be pending independently. Sampling an out-of-range input alone cannot raise an interrupt. The threshold output pin remains unmodeled.

404 workspace tests passed, including shared channel comparisons, selective clearing and late unmasking. The five local firmware screen, CAN and PWM comparisons matched the previous implementation. The twelve scenario cases now contain 199 checks with the expanded reset case.

## 2026-12-30 · First disputed write across timing profiles

The [reset case](../example_assets/scenarios/first-reset.ipc) now records the issuing state and checks a single attempted instruction through checkstop and reset. All three timing profiles passed 21 assertions each. The [observations and errata review](emios.md#reproduce-the-failing-store) narrow the disagreement to the response at the peripheral boundary. No change to the register-map experiments or guest exceptions. A real device or equivalent independent trace is still needed.

## 2026-12-30 · External graphics chip and transmit FIFO

Added the independently reusable [serial_nor package](../packages/serial_nor/src/lib.rs). The [QuadSPI transmit engine](../packages/mpc5606s/src/quadspi/tx.rs) now separates a completed serial transaction from an external array pulse. A chip-select edge can leave a change pending through a controller reset. An incomplete transfer or starved FIFO leaves the page uncommitted in this model. NOR-01 through NOR-04 record the assumed part behavior. Device identity, exact timing and the effect of removing supply remain unverified.

401 tests passed, including a VLE test where CPU loads, display reads and debugger peeks saw one committed word and a prior checkpoint preserved the earlier view. Status, wrap, protection defaults, overflow, underrun, sector boundaries and reset ordering use synthetic inputs. The five earlier reference images and traces matched. Across all three timing policies the original first-screen workload performed one explicit status read and no external modification. The native app passed the extended input, event, lighting, drive, standby and serial tests. The CLI replay reproduced all 3,681 recorded events.

## 2026-12-30 · Reusable event history

Added a [generic timestamped history](../packages/debugger/src/timeline.rs), the [bench observer](../full_emulator/src/events.rs), desktop **Processor → Events**, session metadata and retained CSV exports. This view separates the device tick, the observation boundary and a faulting instruction. A report never performs a peripheral bus read. See [coverage and usage](debugger.md#event-history).

392 tests passed. The strict run showed checkstop and reset at the same tick, with the original instruction PC and new entry PC both recorded. The standalone PBL and application bus-off cases recorded distinct exits. The shutdown case retained the final blank scan, display off, standby, CAN wake and first populated screen after wake. The Mac and CLI produced byte-identical CSVs for the synthetic case and first strict reset. An independent replay matched 3,668 recorded events with the full native checks enabled.

## 2026-12-30 · Mapped graphics transfers

The [Board estimate](timing.md) now uses the serial clock and programmed AHB read bursts for CPU and eDMA graphics accesses. Fixed and CPU-only keep the earlier direct path. The [controller notes](quadspi.md#memory-mapped-bursts) separate data already in the buffer, an outstanding delivered word, the effect of a clock pause and unavailable chip behavior. A direct write to the active serial aperture now goes through guest bus error handling.

389 tests passed. The first AJ/RH menu moved from scan 86 to 87 on the Board estimate while the image stayed identical. The 643 CPU reads and 52,147 eDMA reads accounted for the same total as the earlier model. All three timing profiles matched their own repeated traces, including the no-cache first-frame comparison on the two estimates. The Board-timed Mac app checked both masters and reproduced all 4,361 recorded CAN events in an independent CLI replay.

## 2026-12-30 · Resume held bus operations

A partial long instruction now keeps its first halfword. Split loads and stores retain completed lanes. Multiple transfers resume at the next register and physical address even if the instruction already overwrote its base register. Functional reset discards unfinished work. [CPU-07](restrictions.md) explains interrupt and timing treatment.

381 tests passed. Six [synthetic bus tests](../packages/e200/tests/held.rs) cover repeated stalls, exact beat order, effective address, reset, checkpoint state and delivery boundaries. Profiling revealed that saving progress on every slot reduced throughput. Moving error handling and fallback timing out of the normal path recovered most of the difference. A 10-second steady drive with the LED pair completed in 9.95 seconds at CPU timing and 8.93 seconds at board timing, before adding serial mapped-read timing. End-to-end CPU-timed output agreed with the previous interpreter. Host load can still put either estimate below real time.

## 2026-12-30 · Serial graphics reads and DMA

The [QuadSPI receiver](quadspi.md) now advances at serial word boundaries. A 60-byte capacity was previously treated as a command length limit. The [ring](../packages/mpc5606s/src/quadspi/rx.rs) permits a longer read while space is available. Overflow sets the guest flags and leaves the unread data intact. DMA receives source 6 when enabled. The CPU and DMA consume data differently.

All 375 tests passed. A synthetic guest configured a 127-byte transfer through the actual board and DMA interfaces. An independent 275-byte stream was restored midway and matched from the same tick. The five reference screen, CAN and PWM comparisons matched the previous model. AJ used a single explicit status command by the first screen. Most of its graphics data came through the separate memory aperture.

## 2026-12-30 · Command-line source layout

Moved argument parsing, hardware and link setup, batch execution, pipe and scenario setup, and exports out of the 851-line entry file. The [source map](architecture.md#command-line-entry-points) points to each owner. The portable core and GUI have no dependency on these launch types. Help and invalid option combinations now return before firmware access.

All 369 Rust tests passed. A separate comparison against `a23e8cb` covered 49 commands including successful and stopped boots, binary session output, invalid inputs, replay, display files, chip copies and diagnostics. The comparison omitted nondeterministic host elapsed time. Two invalid command combinations retained the same exit code and error while dropping a premature synthetic-test banner. No other differences were observed in the comparison.

## 2026-12-30 · Ford ZIP input and checking a profile before power-on

Added [direct ZIP import](load_firmware.md#direct-ford-zips) to the standalone image crate. It reads stored and DEFLATE members entirely in memory. Selection uses the VBF type. Duplicate roles fail, and unselected slots remain untouched. INPUT-03 lists the host limits. The [profile checker](load_firmware.md#check-a-set-before-boot) uses the same import path as a full run and returns before the first instruction or any capture file is created.

The local AK and RJ archives used two different ZIP descriptor layouts. Their normalized images matched the unzipped pair. Application-only imports from the two archives, the two standalone files and one combined archive gave the same first LCD, CAN and gauge traces. With the original PBL, ZIP and unzipped inputs produced the same four-second PBL/SRAM path and zero application retirements. The check also reported odd and absent-region entries in synthetic images without changing them.

367 tests passed. The native input sheet reported valid and incomplete test files and loaded a private ZIP pair with As-Built input. A second worker reached a firmware screen in application-only mode. Checking inputs left the first worker's tick and retirement count unchanged. The image reader gained no third-party dependencies.

## 2026-12-30 · Timed drives and Track Apps

[Signals → Drive](driving.md) sends timed inputs to virtual modules. The public driver interpolates speed and RPM, calculates acceleration and integrates distance. Its checkpoint includes the starting values and temporary pedal input. The virtual ABS model adds a speed estimate and a separate pedal message. Disabling each status reproduced a missing or canceled test on the supplied AJ/RH files. The host never calls a firmware function or writes to guest RAM to arm an app.

Three [new scenarios](scenarios.md) passed 60 checks. Automatic Start and Countdown Start displayed 6.0 seconds for 60 mph under the default test settings. Brake Performance returned 3.5 seconds, 145 feet and 0.81 g. The numbers are visual observations. The scenarios assert signal transitions and compare complete images and traffic. The Mac worker also passed pause, hold, manual edit, restore and ignition-off checks.

The project now passes 361 automated Rust tests. All twelve text scenarios passed 183 checks. The native smoke run included CAN bus-off, drive controls, sensors, lighting, virtual standby, recording and serial transport. A separate CLI replay matched all 3,642 events. The 12-case [boot comparison](boot_cases.md) was repeated. All five previous LCD references matched. The added message changed the wire trace, CPU counts and chip activity. Repeated traces, paced execution and fresh decoding matched their corresponding updated baselines. See [timing](timing.md), [DMA](dma.md) and [EEPROM](eeprom.md).

The new inputs are based on guest observations. Sender assignment, health bit semantics and cadence need independent physical measurements. The speed ramp is a configurable stimulus without a drivetrain or tire model.

## 2026-12-30 · CAN bus-off and two distinct firmware responses

The optional [transmitter fault](can.md#bus-off-and-recovery) affects only outgoing attempts by one virtual controller. A local readback failure ends a frame during the control field. The separate missing-ACK case remains error passive. The wire observer counts actual idle groups and handles early, late and automatic release. New [debugger stops](debugger.md) freeze the bench at the entry boundary before software can clear the status. The hardware monitor shows the entry count and three distinct exit paths.

The supplied application and standalone PBL took different paths with the same synthetic fault. [AJ](../example_assets/scenarios/bus-off.ipc) reset FlexCAN while the application kept running. In the [PBL-only test](../example_assets/scenarios/pbl-link.ipc) a requested Tester Present response reached bus-off and the guest requested an MCU software reset. A new virtual client received the same healthy response after restart. The fixed run observed entry at tick 307,431,813, the next CPU boundary at 307,431,816 and reset at 307,432,028. Other clock policies moved those ticks. Both scenarios passed 41 checks together under each of Fixed, Core and Board.

354 workspace tests passed. The offscreen native app also verified a stop while driving, resumption from a checkpoint, the expected peripheral reset, a separate ACK outage, lighting, sensors, standby, CAN wake and virtual serial operation. The portable replay matched all 3,585 recorded events. Five normal firmware comparisons stayed unchanged. No vehicle or electrical fault was involved. Peer flags, bit synchronization and the synchronous soft reset acknowledgment are provisional.

## 2026-12-30 · Timed code arrays and live reset entries

The [two code arrays](code_flash.md) now have separate scheduled controllers. The processor issues live mutable fetches. A fetch or data operand can wait on one bank while other masters access the other. Each new reset reads the committed vector in its selected boot mode. A copied machine keeps an independent view of pending operations. The CLI, Mac monitor and [session header](session.md) expose phases and per-bank counts. Downstream implementations of `e200::Bus` must change `fetch16` to take `&mut self`.

All 346 tests passed. Synthetic instructions executed freshly committed bytes, continued from the other array, triggered instruction transfer error handling and distinguished a reset before completion from a reset after completion. All 12 code sectors were checked. The five reference screens and bus comparisons matched. Strict AJ still requested a reset on the first disputed channel store. The native LED-pair run verified sensors, lighting, five minutes of virtual standby, wake and the serial adapter. All 3,602 rows from the Mac CAN capture matched the portable replay.

Controller behavior is covered by synthetic tests. No physical timing traces, ECC bits, mask-specific factory settings or OEM SBL sequence were available. Interrupted cells retain their previous bytes by assumption. External graphics storage is still immutable.

## 2026-12-30 · Text tests and an embedded Rust client

[Seven portable scenarios](scenarios.md) passed 82 checks with the corresponding synthetic or private inputs. They cover the nominal LCD, first strict reset, pressure and supply changes, lighting and EEPROM, acknowledgement loss and restoration, a virtual adapter response, standby and wake. The virtual adapter case also passed with the PBL alone. A deliberate model failure requires an expectation for the affected reply. A regression caught the case where adding `quit` lost that acknowledgement. All 336 workspace tests passed.

[Session::submit](../full_emulator/src/session/mod.rs) now drives the command parser for both the desktop protocol and the CLI scripts. The typed reply and serialized replies matched byte for byte in the synthetic integration check. Checkpoint state excludes captures, host writers and serial clients.

## 2026-12-30 · Gauge inputs and supply behavior

Added [independent PCM and board inputs](sensors.md) alongside live hardware scanout on the Signals page. All 331 tests passed. Raw ADC 36 changes stopped and restored panel scans while the CPU ran. The firmware interpreted both fuel senders independently. Five cold trials changed the reported range and winding position consistently. The guest produced the low-oil-pressure warning, the separate acknowledgement state, the temperature readings, and the two idle notices. Both overpressure and vacuum used the guest gauge. No graphic, text or warning is injected.

The sender defaults retain the original parked behavior. The former 130 °C coolant cap was an implementation choice. Samples now respect the field width, so previously clipped high inputs can change behavior. Hardware calibration remains unverified.

## 2026-12-30 · Special registers and conditional transfers

The [register model](processor.md#register-access-and-identity) now distinguishes invalid selectors, read-only references, optional identity inputs and known debug coverage gaps. Added scratch and debug-save register pairs, power-state controls, a gated debug return, the remaining memory-barrier hints and [load-reserve / store-conditional](processor.md#reservations). PIR, PVR and SVR can be supplied explicitly. Missing version reads stop at the original PC. The Mac debugger now exposes the additional state.

All 326 tests passed, including reserved selectors in both privilege states, retry after supplying an identity, alignment before bus access, conditional store rejection and reset retention. A signed Mac check covered profile encoding and invalid ID detection. Five reference screen and bus comparisons matched. In a separate 20-second drive using the LED pair the session sustained 3.10× fixed, 1.12× core and 1.16× board timing on the development Mac. These are throughput observations. Processor timing and external reservation management still require hardware evidence.

## 2026-12-30 · Functional processor reset

[Core reset](processor.md#reset-classes) now preserves the unaffected groups listed in e200z0RM Table 2-14. Two synthetic checks retain general and saved exception state through software reset and checkstop release. The earlier test expected GPR3 to clear. That was a cold-start assumption. All 313 tests passed. The strict eMIOS discrepancy persisted at the same write and the five open-bus firmware comparisons still matched.

## 2026-12-30 · Firmware-controlled instrument lighting

Added a standalone [I²C bus and 16-channel driver](lighting.md) without external dependencies. The optional pair acknowledges real master transfers on I²C1. The dimmer is an external BCM input. The dial renderer observes the resulting group and channel values and the separate white timers. The exact devices and optical mapping still need board evidence.

The native AJ/RH test used the wheel to select Purple, Blue, White, Red, Green and Ice Blue. The device readings changed with the guest choices. Lower dimmer levels reduced drive on both chips. A separate run selected Red, waited for standby, saved the external EEPROM, and restored the same red outputs on a new boot. Holding a nonzero request after key-off changed shutdown behavior. This is now explicit in the Signals page.

312 tests passed. The combined signed window test also passed five minutes of stopped clock time, wake, local serial communication and replay. The CLI reproduced all 3,608 rows from the light-enabled Mac recording. The original open-bus frame and traffic checks still match.

## 2026-12-30 · Timer and ADC requests, DMA priority handover

Separated the [request mux](../packages/mpc5606s/src/dma/mux.rs) and [arbitration](../packages/mpc5606s/src/dma/arbitration.rs) from operand movement. PIT channels 0–3 can now trigger an asserted source. Fixed-priority preemption waits for the full mixed-width operand group, permits one suspended channel and guarantees a full group on resume. Two timer banks can select DMA in place of the shared interrupt. The ADC can clear requests either at acceptance or by reading the corresponding result register.

302 tests passed, including all four timer routes, a withdrawn grant, concurrent requests with preemption disabled, an interrupted checkpoint, a duplicate priority error, sibling channel interrupts, and both ADC release modes. [The DMA notes](dma.md#triggered-requests-and-preemption) identify modeled inputs. Channel mappings, handoff delay and the analog source model still need physical evidence.

## 2026-12-30 · Linked DMA descriptors

The eDMA engine now [reads successor descriptors](dma.md#descriptor-reload-and-channel-links) over the guest bus and samples dynamic links at completion. The byte-count error was previously recorded as SGE. The status now distinguishes NCE from an unaligned scatter/gather address. A synthetic VLE program wrote its second TCD into SRAM and both transfers completed. The 293 passing tests include interrupt ordering, mid-reload restore, abort, late configuration and independent error paths.

## 2026-12-30 · Recover sustained real-time performance

The release build keeps the board clock, interrupt check, fetch, optional timing and execution calls together in the interpreter loop. Compared the [30-second driving workload](performance.md#sustained-driving-through-the-session-protocol) against `ad36823`. The session rate went from 0.92× to 1.08× for Core, 1.03× to 1.18× for Board and 2.57× to 3.24× for Fixed. The complete replies matched per timing profile. A larger cache and a different memory representation did not establish a consistent gain and were left out. No change to instruction costs or background devices.

## 2026-12-30 · Data flash and desktop capture boundaries

The [internal data bank](data_flash.md) now has its own clocked controller. Synthetic firmware held the same load during a program under all three timing profiles, while the external bus started a transfer on schedule. A reset of the saved mid-program state left the prior cells intact. Separate tests cover paired word latches, protected sectors, one-way bit changes, erase suspension, abort, DMA stalls and ECSM vector 9. The Mac, session and CLI can save committed user bytes to a new private file. Code and graphics flash modification remain open.

A 65,536-byte synthetic bank round-tripped unchanged. The CLI rejected an attempt to save over its input. The blank Mac and CLI exports matched byte for byte. The reference AJ/RH first LCD remained at scan 87 and made zero data-bank reads. No genuine internal data dump was available.

The Mac harness twice observed a paused count one in-flight reply behind the writer. The recorded file reproduced all 3,542 rows on replay. Pause now requests its refresh immediately and the harness waits for the final exchange. The first corrected run and three repeats had identical display, writer and CSV counts within each run. The workspace passed 285 tests.

## 2026-12-30 · STANDBY, wake reset and needle retention

[Power tests and reproduction steps](power.md) cover the complete request, halted time and wake reset. Ten, twelve and thirteen seconds of post-key-off transmission reached the low-power request. Five seconds kept the application active through a ten-minute trial. Ten seconds is now the provisional configurable default. The first successful wake exposed a 61-unit gauge offset from resetting an external rotor along with its controller. Releasing the bridge while preserving shaft state restored repeatability through two consecutive wake cycles.

With the local AJ/RH PBL, EXE, graphics and logical EEPROM in Unused slots, the fixed run stopped at reference tick 6,670,158,224. The board-timing trial stopped at 6,668,537,554. Both used eight seconds of powered inputs before key-off. A CAN1 wake hit the PBL reset entry with WISR bit 5 set. Restoring a sleeping checkpoint reproduced all 2,837 traffic rows and pixels of a three-second door trial. Separate holds of 300 and 400 seconds left the retirement and scan counts unchanged.

275 workspace tests passed, including standby admission, W1C, clock gating, register and RAM retention, timing profiles and debugger boundaries. The signed Mac window test exercised a five-minute hold, a wake, the restored panel and both large needles. All 3,587 logged events from a separate desktop recording were reproduced against the CLI. The five earlier screen, CAN and motor comparisons still match. Strict reset behavior is unchanged. No physical cluster comparison is implied.

## 2026-12-30 · Wake edges from the actual wire

The CAN1 RXD tap is now independent of FlexCAN clocks, bit timing, identifiers and mailboxes. Synthetic tests exercise bit order through a mid-frame status clear, inactive controller, wrong bus and persistent routing. All 266 workspace tests passed. With the same 120-second quiet case as below, opening the virtual driver door now elicited 150 firmware frames in two seconds. At key-on the full LCD returned. At engine start the tach coil model went from 256 to 4444 phase units. The CPU remained awake throughout that run. PB10 is inferred from pin capabilities and the WKUP5 falling edge, pending a wiring check. See PIN-02 and WK-03.

## 2026-12-30 · External modules after key-off

The five scheduled modules previously transmitted indefinitely. They now share an adjustable key-off delay, with an explicit option to preserve continuous traffic. The reference five seconds is an estimate. In the first test with the new delay the guest stopped sending, but continued scanning through 120 seconds and did not respond to the door and ignition cycle. That build lacked the physical CAN-to-WKPU connection. Timer, module selection and session restoration tests pass. See [session controls](session.md#external-module-power) and VEH-04.

## 2026-12-30 · Long key-off regression

A longer run reached a previously unobserved shutdown sequence. The former PWM validation stopped on an inactive shadow-period write. [Buffered period handling](emios.md#shutdown-writes) now preserves the active value until its actual transfer. The [DMA engine](dma.md#cancellation) accepts idle, normal and error cancellation. Five new tests cover both changes. 261 workspace tests passed.

At fixed timing after 4.5 seconds ignition, 3.5 seconds running, then key-off, the firmware reached its STANDBY mode request at reference tick 6,670,170,624 with zero invalid PWM reloads. This uncovered a distinct power-mode gap. The firmware armed a falling edge on WKUP5. The long-run observation uses Unused slots and has no independent electrical capture.

## 2026-12-30 · Streaming CAN recording and session exports

The Mac app can [arm or end recording](recordings.md#record) with ⌘L. The CLI, desktop and interactive stream share the same writer. The session accepts a one-reply CSV request and can export final device reports on clean exit. A pause now requests a fresh view at the same tick so the displayed counters agree with the final completed slice.

256 Rust tests passed. The offscreen Mac harness verified an empty paused capture, a complete recording beyond the visible table limit and serial cleanup on both profiles. Replaying a live 3,560-event recording through the CLI reproduced the full CSV. The included six-frame synthetic log demonstrates independent wires and arbitration.

## 2026-12-30 · Offline CAN recording playback

The [wire player](recordings.md) accepts external rows from an emulator report or compact candump files. The host can substitute or combine the recorded source with simulated module traffic. An independent selector input matters even when CAN traffic comes from a file. External traffic survives a board reset. LOG-01 reports exclusion of prior guest transmissions. No identifier, service or data allowlist is applied.

253 Rust tests passed. The Mac test loaded a saved Gauge Detail recording, verified outgoing traffic and replayed from a checkpoint. Each of five reference recordings reproduced its BMP, CAN and PWM outputs. An isolated comparison also matched chip content and timing. This exercises software recordings. Physical wire and discrete-input measurements are still needed.

## 2026-12-30 · Integer exception flags and reversed transfers

Moved integer operations into [alu.rs](../packages/e200/src/alu.rs). Implemented carrying and extended add/subtract families, overflow-enabled forms and sticky SO, CR0 recording order, `mcrxr`, and indexed byte-reversed data operations. Added a [processor guide](processor.md) for extension and regression checks.

246 tests passed. Widened reference arithmetic covered 4,536 edge and flag combinations plus zero, minus-one, negation and sticky overflow cases. Reversed loads and stores covered all word offsets. AJ/RH first-screen, CAN, PWM and register reports agreed. Invalid division still stops at the host as documented under CPU-01.

## 2026-12-30 · VLE comparisons and branch control

Replaced the special case for clearing or setting CR0.EQ with the eight condition-register logical operations. Added field moves, halfword compares, nonzero comparison result fields, all 16 conditional branch inputs, both decrement-and-branch conditions with link, all 32 integer-select bits, scaled carry and record forms, rotate and signed halfword update forms. The same branch predicate feeds execution and the instruction estimate.

242 tests passed. [Condition tests](../packages/e200/tests/conditions.rs) sweep truth tables, source/destination overlap, all field pairs, signed and unsigned relations, link and counter behavior, and the result with XER.SO. The first AJ/RH menu, CAN, PWM and register coverage exports were unchanged. The [VLE manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf#page=141) remains the reference for operand fields.

## 2026-12-30 · Software exceptions

Implemented [program and system-call entry](architecture.md#program-exceptions-and-system-calls), including precise resume state, privileged instruction checks on recognized operations and all trap-word predicates. The exception record now uses an optional bus fault. The desktop shows the instruction address and cause at an exception stop. External entry now clears problem state while preserving the original MSR for return.

233 tests passed including every trap-word selector on signed, unsigned and equal examples. The baseline AJ/RH first menu, MMIO, PWM and CAN reports agreed. CPU-05 distinguishes modeled software causes from unknown words. Extra debug-unit returns, full serialization and incomplete instruction classes remain open.

## 2026-12-30 · Instruction and board timing alternatives

The [timing selection](timing.md) separates core issue costs, demand flash reads and peripheral bridge waits from fixed four-clock execution. The new millisecond CLI budget and session carry over instruction-boundary rounding. Standalone tests inspect timing terms, dependency stalls, buffer replacement, cold reset, checkpoint replay and split versus continuous time. A distinct profile page on the Mac adds the timing model and EEPROM cycle. Save panels check selected image paths.

227 Rust tests passed. All three policies agreed on the first menu and Gauge Detail BMPs, while their CAN overruns, EEPROM commit counts and instruction counts differed. The optimized board estimate sustained 1.17–1.21× modeled time in the longer test. The Mac board-estimate scenario passed clocked firmware, CAN reconnect, replay, register inspection, chip snapshots, serial operation and shutdown. Without a physical reference the fixed profile remains the comparison default.

## 2026-12-30 · Split transfers, alignment and boot memory

Implemented [ordered scalar transfers and alignment interrupts](architecture.md#scalar-and-multiple-transfers). Misaligned multiple transfers now fault before touching the data bus. An optional [MCU ROM image](load_firmware.md#optional-mcu-boot-memory) supplies only its actual byte range. It never changes the selected reset path. The high half of the window remains unknown with an 8 KiB file.

214 Rust tests passed. The Mac harness loaded the previous profiles and passed both window and serial scenarios. A synthetic last-byte access crossed the 32-bit wrap into low flash. The missing-DATA run now identifies the first unavailable byte at 0xFFFFFFFF after one external read. This is a model stop. The AJ/RH first menu, CAN, PWM and MMIO reports matched their baseline. No real MCU ROM was available for validation.

## 2026-12-30 · Boot and absent-input comparison

Added `--trace-regions` with a standalone counter in the debugger package and read counts from the board. The Mac monitor identifies the current address range. Repeated [12 boot cases](boot_cases.md) with and without the counter and tested a virtual Tester Present exchange. All 204 workspace tests passed.

The PBL with the intact distribution AK/RJ files did not execute from application flash in a two-minute strict run. The virtual adapter still received a guest reply. The installed AJ/RH inputs entered the application, and the AK/RJ application-only experiment reached a menu. Missing DATA exposed an unmapped halfword read. The simulator reported a model stop. The runtime does not select a different entry point or synthesize missing installer state.

## 2026-12-30 · Instruction throughput and equivalence

The [core loop](performance.md#execution-paths) returns on events, time boundaries and budgets. A small decode table checks all fetched bits before reuse. Direct and observed paths remain available. Guest-written instructions and failed second fetches have their own tests. Three first-menu plus ten-second idle runs measured 3.51–3.76 times modeled speed on Apple Silicon.

The previous build matched the new accelerated and uncached paths, including EEPROM, CAN, PWM, MMIO, frame and register comparisons. The earlier pre-gating reference differed on AK/RJ. A trace confirmed CAN1 was frozen at the start of an incoming vehicle frame. Skipping that partial reception moved the first menu to scan 88. See the [CAN timing note](can.md#what-the-reference-run-showed). Both FORScan paths agree. All five reference image comparisons passed.

## 2026-12-30 · Run-mode clock gating

The MCU now applies [peripheral clock gates](clocks.md) to peripheral time and DMA requests. Status words are visible in clock traces and session reports. The guest fixture requests clocks through the real controller interface. Separate peripheral tests can start from an explicitly prepared DRUN group. The FR33 machine starts with all run policies cleared.

195 tests passed. Tested a paused conversion with an active PIT, motor, timer, flash command, mux, display, late CAN enable, and interrupted receive and transmit. An external frame cannot be received from its tail. Active and idle wire timing and the same behavior through large and smaller steps have focused checks. The first AJ menu, its PWM, CAN and assumed-write reports and strict error addresses were unchanged. Bridge documentation and the two observed RUN0 transitions still leave the address-map question open.

## 2026-12-30 · Committed virtual EEPROM state

Added [pin-level transaction reports, selectable cycle time and saved chip copies](eeprom.md). The guest sees the same virtual Microwire chip. The desktop and CLI save either polarity to new files. Tracing records operations, deadlines and counts without word values. A saved file cannot advance a pending operation, and resetting the CPU leaves the external chip powered.

187 Rust tests passed. Tested disabled writes, enable, pending snapshots, write-all, erase-all, wraparound, immediate timing and transport framing. The local 2 ms run matched the previous first BMP, CAN and PWM exports. Both polarities agreed at 0, 2, 5 and 10 ms. The 2 ms physical snapshot booted to the same menu as the original logical input. The Mac window tests verified timing, polarity and refusal to overwrite an existing synthetic output. Physical cycle time and power interruption behavior remain unknown.

## 2026-12-30 · Fresh Mac build

An empty build directory exposed a dependency on the macOS icon converter. It rejected the generated icon set in a restricted session and accepted the same files in an ordinary process. The builder now calls ImageIO directly to create and reopen all ten standard and Retina representations. A new Mac build from source with an empty Cargo home passed in the same restricted session, including the signature check and synthetic run. No package download or GUI launch was needed.

## 2026-12-30 · Processor debugger

[Host stop conditions](debugger.md) cover entry, hex PC, accepted interrupt, delivered exception, guest reset and scan. The CPU, board and vehicle receive no debugging state. The Mac panel, CLI and session expose registers, optional bounded history and a one-shot pause. The CLI reports an unmet target as inconclusive. Checkpoints retain debugger state.

183 tests passed. Verified both Mac profiles including scan stop, step and serial cleanup. The original PBL reached the AJ entry at tick 2,574,800 after 413,515 retirements. The first strict checkstop now follows 635,791 retirements after the timing changes. Its unretired attempt and post-reset vector are separately visible. With Unused slots the first vector-184 interrupt arrived at tick 90,240,820. Enabling history preserved the first menu, CAN and PWM reports byte-for-byte.

## 2026-12-30 · CAN acknowledgement, fault status and retry

Added missing ACK waveforms, failed attempts, warning and error interrupts, passive suspension and retries to [the virtual CAN link](can.md#test-a-missing-acknowledgement). The CLI, session and Mac monitor can change the peer setting without changing guest registers. Error counters and pending attempts survive a host checkpoint. A board reset clears the controller and preserves the host setting.

176 Rust tests passed. On the AJ/RH run, healthy CAN, PWM, MMIO and first BMP were unchanged. The desktop test captured the menu and hardware monitor, suppressed ACK during a run and checked exact traffic on two reconnects from one checkpoint. Both Mac test profiles passed serial-port teardown. Other electrical errors and bus-off transitions are still open.

## 2026-12-30 · FlexCAN receive FIFO and remote mailboxes

The two controllers now support [receive queues and remote requests](can.md#receive-fifo-and-remote-frames). Replaced the FEN coverage stop with six slots, four filter formats, mailbox fallback, release, warning and lost-frame flags. The guest’s ID masks select traffic. Matching remote-answer buffers put a frame into normal arbitration. A completed outgoing request changes into a receive buffer.

Seven fixture tests checked the queue and remote paths. The full workspace passed 169 tests. The AJ/RH first menu, CAN and PWM exports, assumed-write report and strict error addresses matched the preceding build. This reference session uses regular mailboxes. Queue behavior remains unverified on a physical controller.

## 2026-12-30 · Descriptor validation and pixel operations

[Display](display.md) now supports direct internal tiles, both transparency and luminance sizes, selected-pixel alpha, blend stack limits, gamma, inversion and a frame-counted hardware cursor. Programming errors are latched independently of scan selection. Removed the 1024 × 512 host cap from both rendering and desktop receipt. The ordinary LCD pipeline handles any nonzero dimensions representable by DISP_SIZE. The PDI source and per-pixel bus arbitration still need implementation.

All five reference BMPs changed, with maximum absolute difference one per component. Their CAN and PWM reports matched the pre-change runs. The first populated frame remained at the same retired instruction count with 11 rendered layers and no skipped layers. Added manually checkable pixels, width errors and blink-phase snapshot tests.

## 2026-12-30 · Firmware-programmed display timing

Replaced the nominal 60 Hz scan with the [DCU raster](display.md). The CPU now sees held interrupts, status and masking, register locks, configuration latching and five timing events. AC0 follows source availability. The synthetic VLE program selects its own clock. The desktop inspector and CLI report the modeled panel rate.

Using the Unused slots profile with AJ/RH, the same first populated screen moved from scan 104 at 3,115.260 ms to scan 87 at 3,125.619 ms. The extra time permitted a third EEPROM write to complete. Compared the first BMP, CAN and PWM across ordinary, traced and 1× paced runs. Gauge Detail, Track Apps, Driver Assist, the first menu and the alternate application-only VBF menu still matched the earlier five BMPs. Disabled crystal, strict reset and PBL-only results held. DMA lead, frame phase and hardware FIFO behavior still need a physical timing capture.

## 2026-12-29 · Peripheral coverage and a narrower bus experiment

Added timed RTC, CAN sampler, segment LCD, LINFlex setup and slave input, SPI and QuadSPI read behavior. Moved register dispatch and event scheduling to separate files. The old unconditional serial-flash status constant is gone. The status read now requires command issue and completion. The assumed QE value is documented.

Compatibility now logs 11 unmodeled address accesses on the AJ first menu. All are in the second LINFlex filter bank. The [Unused slots experiment](board_profiles.md) recorded those and 206 eMIOS writes with no other fallback or hidden register storage. Other model gaps and reads retain strict behavior. Strict itself still restarts at the first eMIOS store.

The first menu, Gauge Detail, Track Apps, Driver Assist and AK/RJ distribution screen all matched the earlier BMPs, including both As-Built encodings. A paced replay and unpaced trace produced identical frames, wire reports and PWM results. Synthetic and reference Mac window tests passed with serial cleanup. The two profile choices produce the same menu, which cannot establish the physical bus response.

## 2026-12-29 · DMA and I²C

Replaced immediate copies with timed, interleaved transfer beats. Removed the 16 MiB synchronous-copy ceiling and the nested-start rejection. The PBL now waits for actual copy progress. AJ entry moved from instruction 413,444 to 413,516. The observed first menu remained byte-identical. 110 unresolved addresses accounted for 126 accesses, plus the separately counted transfer-error path. The PBL-only and AJ communication checks still passed.

The [I²C experiment](dma.md) compared no slave, one fixture and two fixtures. With both 0x60 and 0x61 attached, the firmware completed 1,411 DMA major loops compared with 286 without either. The fixture does not identify the external chips and is never enabled by default.

## 2026-12-29 · Live serial timing and display load

Verified the installed application from a separate process through the PTY it created. ELM and DVI traffic both reached the live AJ application, which returned peer-presence replies. A live frame list originally raised latency to about 100 ms per exchange. Replaced the per-snapshot SwiftUI row reconstruction with a native table, decoupled inspector refresh and serviced pending serial input immediately. In the same local setup with the monitor open, 20 sequential binary replies took 8.27–56.99 ms with a median of 20.15 ms. These host measurements include window scheduling and are not a USB benchmark.

## 2026-12-29 · Virtual serial adapter and extended drive

Added a [reusable FT-style adapter](adapter.md) to the Rust workspace. The native Mac transport creates an optional PTY. A normal peer-presence request received independent guest transmissions from the PBL alone and from AJ. The observed receive and transmit buffer numbers differed between those stages. The synthetic LCD test had no ECU reply. The offscreen Mac checks exercised raw PTY setup and teardown. These checks do not validate other services or real hardware programming.

A 60 mph vehicle input over roughly 94 modeled seconds crossed the earlier 0.6-mile boundary. The firmware display advanced 1.5 mi and retained the total through key-off. No guest trip memory was supplied by the host or written back to the selected file.

## 2026-12-29 · Native Mac host, vehicle and physical outputs

Added dual-bridge phase tracking and timed stall intervals. A sweep of external speed and RPM inputs yielded 256 phase units on both large dials at rest, 41,178 on the tachometer with an 8,000 RPM request and 41,338 on the speedometer with a 160 mph request. The face uses those provisional endpoints only. No intermediate readings are corrected to the requested sensor value. See DIAL-01 and MOTOR-02.

Added the [Mac application](desktop.md), [session endpoint](session.md), independent virtual module controls, rolling trip samples and a one-slot checkpoint. The source has no firmware assets or personal profile. The first AJ/RH menu uses 174 unknown register addresses and encounters 206 separate disputed writes. Key-on, key-off, selector display, hood warning, wheel navigation and motor changes were observed in compatibility mode. A checkpoint replay reproduced the same frame, CAN traffic and motor positions. The live desktop ran at 1×, reached Gauge Detail using the keyboard and restored its previous state after a single step. Lamp, analog and mechanical calibration remain unverified on hardware.

The Mac smoke build can render the test and real input scenarios offscreen. It does not check the installed app’s file access. A live install test exposed an input-open wait from Downloads. The host now shows a cancellable waiting state, and the private development profile points to separate verified working copies.

## 2026-12-29 · Two timed FlexCAN banks

CAN0 and CAN1 now have independent message buffers, interrupts, masks and clocks. The virtual network includes ID arbitration, CRC-dependent stuffing, intermission and a passive CSV trace. The previous implementation used different receive filters depending on the interrupt mask. Mailbox acceptance now follows the programmed acceptance masks. See [CAN timing and observations](can.md).

On the AJ/RH compatibility run CAN1 received 2,529 frames including 39 startup overruns and transmitted 221 by the first populated screen. There was one rate mismatch during clock switching. The MMIO report fell from 280 to 203 unknown addresses with the same 206 disputed transfer errors. The earlier screen and three menu captures still match byte-for-byte. Traced, paced and free-running captures agreed on first LCD, PWM and CAN results. Three 10-second idle extensions ran at 2.58–2.65×. No physical link was attached.

## 2026-12-29 · Transfer errors through the core and reset controller

**Change.** Modeled precise instruction and data storage exceptions, machine check, critical return and checkstop. A missing hardware implementation remains a host error. Added RGM checkstop reset and preserved the last failing PC, MSR, tick and bus response for inspection.

**Result.** Strict AJ reset reached the same contested eMIOS address three times in two million attempts. The first checkstop occurred after 635,719 retirements. The board restarted the original PBL on each occurrence. The PBL alone ran 16 million instructions. The compatibility first menu and MMIO report remained byte-identical to `44ae481`. Synthetic tests cover the vector selection matrix, critical return, disabled resets and a double fault. The physical device map and bus response still need independent evidence.

## 2026-12-29 · eMIOS and sound logic

**Strict boot result.** The original PBL still reaches AJ application main. After 635,719 retired instructions, the next word store targets `0xC3FA0020` at PC `0x000884EE`. That slot is absent in the provisional device map. The host returns `TransferError` before the store retires. The [map discrepancy](emios.md#why-strict-mode-restarts) and missing e200 exception delivery remain open. No physical bus error has been observed.

**What changed**

- Added module and per-channel gates, auxiliary clocks, buffered PWM updates, forced matches, input and output routing, status flags, grouped interrupt lines and the digital sound mixer. The mixer resolves short pulses and simultaneous edges between CPU instructions.
- Exposed live and pending comparator values, rates, edge counts and pad assignments through `--pwm-report`. Added `kind` and `first_tick` to `--mmio-report`. Transfer errors have separate counters from unknown registers and are preserved across guest resets.
- The earlier AJ/RH first menu used 627 fallback addresses. Of those, 136 now have eMIOS behavior, five have sound logic and 206 are classified as transfer errors. The remaining 280 addresses accounted for 3,939 unmodeled accesses. Compatibility mode discarded all 206 disputed writes. No register read or firmware hash determines whether a missing slot is accepted.

**Recorded checks**

- The workspace grew from 59 to 80 synthetic tests. The CPU-driven test emitted 100 pulses each shorter than an instruction. A separate counter test compares individual reference ticks with the expected duty waveform. A complementary pair of simultaneous edges produced no extra mixer pulse.
- AJ/RH with the full logical EEPROM reached the first populated menu at 49,614,389 retired instructions in compatibility mode. The first menu, Gauge Detail, Track Apps, Driver Assist and the AK/RJ distribution-file screen matched the prior build exactly. The latter used application-only boot with both local As-Built representations. No internal data flash was supplied.
- The first menu had nine active PWM channels. The sound block combined channels 0/21 and 1/18 and selected pad 40. Unrestricted, traced and 1× runs agreed on the first BMP, PWM CSV and digital mixer totals. Three longer runs agreed on the final BMP and PWM CSV. See [performance](performance.md).
- A PBL-only strict run completed 16 million instructions without a transfer error or unknown register. Removing the external source still left startup waiting after one million instructions.

**Next work.** Verify the board and absent-channel response before claiming strict progress beyond this store. Independently, the first chronological unknown in compatibility mode is `0xFFFC0004` in [FlexCAN0](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=73). Separate the two CAN register banks and test their clocks, masks and interrupt groups before assigning a second virtual bus.

## 2026-12-29 · Strict PBL handoff and timed peripherals

**Boot result.** Replayed the original reset path with the local PBL, AJ application, RH graphics and logical EEPROM. Internal data flash was absent. At `a28dfac`, strict coverage ended at the clock block after 15,463 instructions. It now reaches application main without a fallback. The next unsupported operation is an eMIOS0 write. The host stops there, before LCD initialization.

| Strict observation | Instruction number (one-based) | PC |
| --- | ---: | --- |
| PBL main | 15,340 | `0x00004B90` |
| Handoff routine | 413,418 | `0x00004902` |
| Application entry | 413,444 | `0x0000DC00` |
| Application main | 630,168 | `0x000921C6` |
| Unsupported word write to `0xC3FA0000` | 635,695 | `0x000884A8` |

**What changed**

- Separated reference ticks from system cycles. Mode entry requires a complete matching control sequence, including for software reset. Added oscillator wait, PLL acquisition, progressive switching, reset flags and watchdog interrupt-first behavior. The 4 MHz crystal and 200 µs acquisition interval are provisional and configurable.
- Added pin configuration and coherent GPIO latches, edge and wake masks, idle code flash status, interrupt nesting, PIT clock control and four STM compare channels. Corrected PIT channel 3 to vector 127. Vector 62 belongs to ADC0.
- Moved parked analog defaults from a read-time shortcut to the board inputs. The ADC samples at its scheduled deadline, tracks busy and valid flags, and protects unread results. Its physical input levels still need independent measurements.
- Added 25 synthetic tests for 59 total, including ordered events, invalid requests, rollover, missing-source behavior, passive observation, and firmware-independent stimulus timing. Existing reset tests now send both required control writes.

**Recorded checks**

- The PBL without an application completed 16 million strict instructions with no unknown register accesses, resets or LCD. Removing the external crystal on the full input set produced a 16 MHz startup wait for the one million instruction observation. Neither outcome establishes diagnostic availability or recovery behavior.
- In compatibility mode, the first populated scan used 11,644 fallback accesses at 627 addresses, down from 20,600 at 923 addresses. It had 11 layers, 22,697 foreground pixels and no skipped layers. The guest made 715 external EEPROM reads and two writes. These were in-memory chip operations. Source files stayed unchanged.
- The first menu, Gauge Detail, Track Apps and Driver Assist BMPs each matched the previous Rust build byte-for-byte. The first menu and MMIO counts also matched with clock and AJ tracing enabled. Pacing at 1× preserved the first menu. Separate AK/RJ VBF application-only runs using text and XML As-Built inputs produced identical frames matching the earlier Rust build.
- See [validation](validate_accuracy.md#repeat-the-startup-checks), [timing](performance.md) and [implementation limits](restrictions.md). No physical cluster was used.

**Next target.** The two [eMIOS blocks](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=71) account for 342 distinct fallback addresses and 6,794 accesses through the first populated scan. Model their counters, channel modes, pin routing and flags. Then recheck strict execution, remaining DMA registers and the difference between observed pin edges and firmware-visible status.

## 2026-12-29 · First Rust bench

**Goal.** Execute the original FR33 reset path, isolate the CPU and inspect a real firmware frame without a GUI dependency. Development is local. The JavaScript checkout stays separate as a reference.

**Decisions.** A Cargo workspace with no third-party dependencies. The CPU owns instructions and registers. The board owns peripherals. The host owns virtual inputs, pacing and explicit experiment end conditions. A separate debugger observes immutable state. The application-only experiment requires an explicit selection and rejects a simultaneous PBL input. There is no automatic second boot path. The parked network sends fixed profile inputs independently of guest memory.

**Evidence.**

- All 38,323 existing reference words decoded. Two register initializations for each encoding, 76,646 single-step comparisons, matched the earlier interpreter for compared GPRs, PC, link, counter, MSR, condition and carry state and captured writes. The comparison used simulated memory values and local reference data. It does not prove correctness for untested operands or agree independently with silicon.
- The first strict run identified a missing software watchdog service register. Added a partial timed watchdog using the MCU reference. Strict now reaches PBL main and stops after 15,463 retired instructions at PC 0x10C2 on an unmodeled 32-bit read at 0xC3FE0000.
- With explicit fallback storage, the installed AJ image and RH DATA plus logical external EEPROM entered PBL main at instruction 15,340 and the application at instruction 352,223. First populated scan 104 had 11 layers, zero skipped, 715 EEPROM reads and two completed writes. The first menu and Gauge Detail each matched every RGBA byte in the prior simulator. This run encountered 20,600 fallback accesses to 923 addresses before the first populated scan.
- A first navigation run showed a brake warning. The parked ABS model was asserting a warning bit. Corrected the host stimulus and added a regression. Re-ran to Gauge Detail, Track Apps and Driver Assist. An isolated PBL-only run continued 16 million instructions without a display.
- The application-only AK EXE and compressed RJ DATA VBFs reached a populated menu using either of two local FORScan backup formats. Their first frames were identical. No PBL hypothesis can be tested in this mode.
- See [performance](performance.md) for timing, [restrictions](restrictions.md) for assumptions and [validation](validate_accuracy.md) for reproduction. Hardware equivalence remains inconclusive. No physical IPC was used for these runs.

**Next work, in order.** Use the first strict stop and the compatibility report to drive clock and reset coverage. Improve register-level checks, CPU exceptions, pulse timing and DMA scheduling. Validate against independent hardware observations where available. Develop wire-level CAN timing separately from peripheral logic. Save complete board snapshots and timelines. Keep the optional adapter and Apple Silicon GUI outside the CPU and board crates.
