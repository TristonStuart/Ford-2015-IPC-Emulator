# Timing and performance

One guest timeline advances independently of the host. The assumed clock is 64 MHz with a provisional four cycles per retired instruction. One modeled second therefore requires 16 million instructions. This assumption is not a measurement of a real IPC.

`full_emulator` reports wall time for the execution interval, including CPU, virtual modules, display composition and any pacing delay. File reads, checksum calculation, compilation, printing and writing output files are outside that interval. Use a release build. Debug speed is not representative.

| Local benchmark | Result |
| --- | --- |
| AJ/RH reset with full logical EEPROM to first populated screen | 3.097 modeled seconds, 0.860 wall seconds, 3.60× |
| Same reset plus 10 seconds at 800 rpm, three runs | 4.149, 4.085, 4.087 wall seconds for 13.097 modeled seconds, about 3.19× |
| First screen with requested 1× pacing | 3.099 wall seconds, 1.00×, identical BMP |

These are single-host observations on an Apple Silicon Mac in compatibility mode, rendering every scan, with no live UI or external adapter. They are not a comparison of complete implementations at equivalent hardware fidelity. The earlier JavaScript measurements involved a different scheduler and some different device models.

To repeat, use the reset example in [validation](validate_accuracy.md). Leave tracing off, then add `--idle-ms 10000`. To test pacing, use `--speed 1` or `--speed 2`. The pacer delays the host when ahead. A requested speed is a target. Events are never dropped to meet it. External real-time clients are outside this milestone.
