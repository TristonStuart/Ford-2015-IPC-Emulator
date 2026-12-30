# Development log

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
