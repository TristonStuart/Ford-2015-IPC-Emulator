# Firmware compatibility and accuracy

**v0.1.0-beta.1 · FR33 reference tests only**

Use this matrix to choose a starting point. File format support and boot compatibility are separate. Each row describes a local observation with one configuration. Release identifiers below are suffixes of specific Ford files. They do not identify every car, calibration or board revision.

| Inputs | Route and model | Observed result |
| --- | --- | --- |
| No personal files | LCD self-test, Strict | Synthetic VLE program draws 480 × 272 color bars. |
| Reference PBL only | PBL reset, Strict | No active LCD expected. The guest answers the virtual peer-presence test. |
| Reference PBL, installed AJ application, RH graphics, logical EEPROM | PBL reset, Strict | Application code executes. A write to 0xC3FA0020 leads to a modeled checkstop and reset. |
| Same AJ/RH inputs | PBL reset, Unused slots | Firmware menu and controls. First populated scan near 3.13 modeled seconds in the reference Fixed run. 217 distinct assumed writes. |
| [GT example](../example_assets/2015_mustang_gt/README.md) with AJ/RH or AK/RJ | PBL reset for AJ/RH or Application only for AK/RJ, Unused slots and LED drivers | Both cold starts showed 4.3 mi. Gauge Mode, Track Apps, Driver Assist and Purple MyColor were present. The gauges, lighting and ambient scenarios passed on each pair. |
| AK application and RJ graphics as distribution ZIPs alone | Application only, Unused slots | [Two-file startup](first_run.md#get-firmware-from-ford) reached the start prompt. Acknowledging OK displayed the Main Menu. No EEPROM, As-Built, PBL or internal data flash file was supplied. Available menus and units depend on configuration. |
| AK application and RJ graphics as distribution ZIPs, FORScan As-Built | Application only, Strict | Application executes and repeatedly resets at the same disputed register in the five-second test. |
| Same AK/RJ inputs | Application only, Unused slots | Menu near 3.23 modeled seconds in the reference Fixed run. The PBL is absent. 217 distinct assumed writes. |
| Reference PBL plus AK/RJ and As-Built | PBL reset, Strict or Unused slots | No retired application instructions and no LCD in five modeled seconds with either model. |
| Reference PBL plus AK/RJ VBFs or ZIPs, logical EEPROM | PBL reset, Strict | No application entry after 120 modeled seconds. PBL responsive to Tester Present. |
| Other revisions or modified images | Explicit choice by the user | Untested. Use **Check inputs**, then inspect execution. No revision-specific patches or automatic model switching. |

AJ/RH refers to the installed raw reference set. AK/RJ refers to FR33-14C026-AK and FR33-14C088-RJ. The [distribution comparison](boot_cases.md) records full-reset versus application-only results. In the [input guide](load_firmware.md) see VBF encoding, ZIP selection, image sizes and polarity. Raw external EEPROM contains 1,024 words. FORScan .abt and supported .ab backups populate only the six configuration blocks. Missing storage starts erased where documented.

## What confidence to place in a run

- **Execution.** A supplied PBL runs from its own vector. Application only deliberately omits it. The internal ROM, exact MCU revision and electrical startup conditions remain unconfirmed. A menu confirms execution under the selected model.
- **The 217 writes.** [MAP-01](board_profiles.md) comprises 206 [eMIOS](emios.md) and 11 LINFlex writes in this reference set. Unused slots is an opt-in assumption applied by register range. The count is observed, never a target. Broader Compatibility also permits additional approximations.
- **Timing.** A speed setting is a request. Fixed, Core and Board estimate instruction cost differently. Read the displayed achieved speed and compare virtual ticks. [Performance](performance.md) and [timing](timing.md) document measured workloads and assumptions.
- **Displays and inputs.** The LCD comes from guest layers. GT and GT350 are host dial selections. Motors, lamps, daylight and MyColor use modeled hardware and provisional physical calibration. The vehicle generates selected signals and accepts playback. It does not emulate all other ECUs.
- **Storage and reset.** Virtual changes are in memory until exported. Real flash interruption, retention and recovery have not been independently validated. Do not treat a successful test as authorization or proof that a physical procedure will work.
- **Serial.** The [virtual adapter](adapter.md) supports a subset of ELM and DVI over a Mac pseudo-terminal. It does not enumerate as USB. The desktop batches replies. High-rate adapter buffering and loss remain uncalibrated. There is no physical vehicle interface.

For exact restrictions and deliberate omissions, use the [implementation ledger](restrictions.md). For the remaining hardware gaps see [hardware coverage](hardware_coverage.md). Reproduce supported checks with the [scenario guide](scenarios.md). Keep captured vehicle data out of bug reports.
