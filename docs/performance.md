# Timing and performance

The [timeline](architecture.md#two-time-units) runs at 64 million reference ticks per modeled second. CPU execution starts on the provisional 16 MHz internal source. At four system cycles per retired instruction the model requires 4 million instructions per second then 16 million once AJ reaches 64 MHz. These costs are estimates. Speed relative to modeled time alone cannot validate execution speed on the cluster.

`full_emulator` reports wall time spent executing the CPU, virtual modules, display composition and any pacing delay. Input loading, compilation, printing the final report and writing files are outside that interval. Keep optional tracing off for throughput comparisons.

| Apple Silicon, release build, Unused slots | Modeled seconds | Wall seconds | Relative speed |
| --- | ---: | ---: | ---: |
| AJ/RH reset with logical EEPROM through first populated scan | 3.1256 | 1.0925 | 2.86× |
| Same reset plus 10 s of idle, three runs | 13.1256 | 4.9242, 4.9215, 5.0995 | 2.57–2.67× |
| First populated scan with requested 1× pacing | 3.1256 | 3.1292 | 1.00× |

All three idle runs produced the same final BMP and PWM report. The paced and unpaced first screens, mixer counts and PWM reports matched exactly. An earlier build (`8a50eba`) measured 3.13–3.17× during the idle test. This version schedules PWM matches and output transitions, including multiple digital edges per instruction. Differences in host load also affect the timings. The host composed every scan at the [programmed DCU rate](display.md). No desktop GUI, physical adapter or live bus was involved. A single host and a partial board model limit how far these measurements generalize.

The first Rust checkpoint (`a28dfac`) used fixed 64 MHz and immediate oscillator readiness. Its first screen took 3.097 modeled seconds, about 29 ms less than this checkpoint. The [blend rounding change](display.md#assumptions-to-verify) altered the first BMP by at most one level per component.

To repeat, use the Unused slots example in [board profiles](board_profiles.md). Leave tracing off, then add `--idle-ms 10000`. To test pacing, use `--speed 1` or `--speed 2`. The pacer delays the host when ahead. A requested speed is a target. Events are never dropped to meet it. A host serial client runs on wall time. Keep pacing at 1× for serial testing.
