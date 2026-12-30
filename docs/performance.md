# Timing and performance

The [timeline](architecture.md#two-time-units) runs at 64 million reference ticks per modeled second. CPU execution starts on the provisional 16 MHz internal source. At four system cycles per retired instruction the model requires 4 million instructions per second then 16 million once AJ reaches 64 MHz. These costs are estimates. Speed relative to modeled time alone cannot validate execution speed on the cluster.

`full_emulator` reports wall time spent executing the CPU, virtual modules, display composition and any pacing delay. Input loading, compilation, printing the final report and writing files are outside that interval. Keep optional tracing off for throughput comparisons.

The following fixed-clock numbers were measured at checkpoint `d0dca47`. For newer measurements including the two alternative estimates see [timing profiles](timing.md#measured-effects).

| Apple Silicon, release build, Unused slots | Modeled seconds | Wall seconds | Relative speed |
| --- | ---: | ---: | ---: |
| AJ/RH reset with logical EEPROM through first populated scan | 3.1256 | 0.7575 | 4.13× |
| Same reset plus 10 s of idle, three runs | 13.1256 | 3.7419, 3.5860, 3.4896 | 3.51–3.76× |
| First populated scan with requested 1× pacing | 3.1256 | 3.1264 | 1.00× |

All three idle runs produced the same final BMP and PWM report. The paced and unpaced first screens, mixer counts and PWM reports matched exactly. An earlier build (`8a50eba`) measured 3.13–3.17× during the idle test. This version schedules PWM matches and output transitions, including multiple digital edges per instruction. Differences in host load also affect the timings. The host composed every scan at the [programmed DCU rate](display.md). No desktop GUI, physical adapter or live bus was involved. A single host and a partial board model limit how far these measurements generalize.

The first Rust checkpoint (`a28dfac`) used fixed 64 MHz and immediate oscillator readiness. Its first screen took 3.097 modeled seconds, about 29 ms less than this checkpoint. The [blend rounding change](display.md#assumptions-to-verify) altered the first BMP by at most one level per component.

To repeat, use the Unused slots example in [board profiles](board_profiles.md). Leave tracing off, then add `--idle-ms 10000`. To test pacing, use `--speed 1` or `--speed 2`. The pacer delays the host when ahead. A requested speed is a target. Events are never dropped to meet it. A host serial client runs on wall time. Keep pacing at 1× for serial testing.

## Sustained driving through the session protocol

The internal flash and standby checkpoint (`ad36823`) was close to real time with the two detailed timing models. Sampling the Apple Silicon worker identified instruction handling, the surrounding run loop, halfword fetches and interrupt checks. Inlining these operations keeps the optional timing state and concrete bus in the same compiled loop. The guest still executes every instruction and accesses both halves of a long VLE word.

The comparison below used a release build on the same Mac with the AJ/RH inputs, logical EEPROM, Unused slots and no separate data flash. Each measurement spans 30 modeled seconds. The ratio is modeled time divided by wall time. It includes the local pipe, rendering, CAN rows and hashing the returned data. It excludes initial startup, the native window and physical device I/O.

| Timing | Prior wall time | Revised wall time | Revised rate | Retirements | Scans |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fixed | 11.6952 s | 9.2571 s | 3.24× | 480,000,000 | 1,504 |
| Core | 32.6780 s | 27.7428 s | 1.08× | 1,578,111,982 | 1,504 |
| Board | 29.0199 s | 25.3504 s | 1.18× | 1,092,245,905 | 1,504 |

Use the [session protocol](session.md) with each timing selection. Start at ignition on and run 3,550 ms. Request OK, 800 RPM and a fastened belt. Run 2,100 ms. Queue Right, Down, Down and run 2,500 ms. Set RPM to 2,250 and speed to 9,656 hundredths of km/h. Allow 3,400 ms to settle. Then time 600 repetitions of `run 16`, `run 17` and `run 17`. Consume each packet before sending the next request. Within each timing profile the two builds produced the same byte stream across the setup and 1,800 measured replies. Other hosts, workloads and timing selections can produce different speeds.

## Execution paths

The [direct-mapped decode table](../packages/e200/src/cache.rs) is a host optimization. All instructions are still fetched from the current guest address space. A long VLE instruction fetches the second halfword even on a cache hit. The address selects a slot, but reuse requires the complete current bit pattern. Short encodings have no upper halfword, while a long instruction always has a nonzero prefix. Immediate branch offsets are applied to the current PC in the executor. A store to executable RAM can change either halfword or replace a long instruction with two short ones.

The table has 4,096 entries. Capacity affects replacement frequency only. Use `--no-decode-cache` or `Machine::set_decode_cache(false)` to disable it. Standalone `Processor::step` and `step_event` always decode directly. `Processor::step_cached` takes an explicit host table.

The [board loop](../packages/ipc_core/src/machine.rs) executes each slot up to the earliest device event, host sample time or budget. Ordinary steps with no event avoid building an empty host report. Every slot checks deadlines and interrupt acceptance. The [bench](../full_emulator/src/bench.rs) returns to the outer host loop each instruction for PC stops, clock observation, instruction history or symbol tracing. Event stops are visible in either loop.

### Comparison with the previous core

A second comparison ran AJ/RH from reset through the first screen and 3 seconds of idle, with the CAN, PWM, MMIO and Microwire observers enabled. It included the same 97,779,715 retirements per run.

| Execution | Wall seconds |
| --- | ---: |
| Previous build `9f5a3f9` | 2.5721, 2.4206 |
| Accelerated build, normal | 1.5883, 1.6899, 1.6039 |
| Accelerated build, `--no-decode-cache` | 1.8400 |
| Accelerated build, `--history 48 --trace-clocks --trace-aj` | 2.2110 |
| Accelerated build, `--no-decode-cache --history 48` | 2.2808 |

Each run produced identical final pixels, chip contents, transaction logs, CAN frames, PWM reports and unknown-register reports. Both decoder settings also matched at the first display interrupt in register values and recent instruction history. [Fetch tests](../packages/e200/tests/instructions.rs) cover executable RAM, length changes and a second-halfword bus error. [Batch tests](../full_emulator/tests/replay.rs) verify before-fetch stops and observer equivalence. Timings vary with host load and the observed workload.
