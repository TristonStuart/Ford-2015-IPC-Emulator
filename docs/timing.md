# Instruction and memory timing

The time model determines when guest instructions and peripherals interact. The speed setting only paces those interactions against the host clock. Use 1× for a real-time external client. A selected speed never adds or drops instructions.

In the Mac application choose **Firmware Profile → Timing and buses**. The **Hardware monitor** reports the timing profile and estimated wait totals. The portable bench accepts the same choices.

| Desktop | CLI | Included costs |
| --- | --- | --- |
| Fixed · 4 clocks | `--timing fixed` | Four system clocks per execution slot, as in the original reference runs. Default. |
| CPU estimate | `--timing core` | Instruction classes, taken branches, multiply and divide estimates, load dependencies and split scalar accesses |
| Board estimate | `--timing board` | CPU estimate plus processor-port flash buffers, QuadSPI graphics bursts and peripheral bridge wait states |

Use `--run-ms 4000` to compare a fixed duration across profiles or `--steps N` for a fixed number of execution slots. Choose one per run. The fixed profile defaults to 64 million slots. The two estimates default to 4,000 modeled ms, because the same instruction count covers less time. The independent `--until-screen` criterion can end any of these observations early. The interactive host uses its own run and step requests.

```sh
cargo run --release -- --timing board --trace-clocks --run-ms 25
cargo run --release -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --timing board --run-ms 5000 --until-screen
```

## How costs are computed

- [Instruction classes](../packages/e200/src/timing.rs) follow [e200z0RM §4.7, table 4-2](https://device.report/m/252f82d48e890c2d28abec4197aa8c3cbc4f8bc66bd0e040de91d47289c7b9a6.pdf#page=81). Typical integer operations issue in one cycle. A taken branch uses two. Multiple transfers cost one plus the number of words. Exception returns use three.
- CPU-04 estimates the multiply duration from the number of significant bytes in the second operand, within 1–4 cycles. Divide estimates use the relative magnitude bit lengths, within 5–34. A preceding load used to calculate the next memory address adds a cycle. Using only its result as store data does not. An extra beat for a word boundary crossing adds one cycle.
- [Flash timing](../packages/mpc5606s/src/flash/timing.rs) uses independent demand-filled 16-byte line tags on the two code banks and one holding tag for data flash. The core port’s buffer allocation, enable and read wait fields come from PFCR0 and PFCR1. A hit adds zero wait states. A miss uses the selected RWSC count, two at reset. These tags store no program bytes and do not influence the separate [host decoder cache](performance.md#execution-paths). See [PXD10RM §17.4](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=652).
- [Board waits](../packages/ipc_core/src/timing.rs) count touched aligned words. Peripheral reads add one clock and writes add two beyond the base memory operation. This uses the possible [PBRIDGE transfer lengths](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=992). The host reports core costs, address dependencies, splits and flash and bridge waits separately. Dependencies and splits are already part of the core cost.
- The [QuadSPI mapped-read path](quadspi.md#memory-mapped-bursts) uses serial clock edges for CPU and DMA accesses with the Board estimate. Its waits advance reference time independently of the ordinary instruction charge. Do not add overlapping DMA waits to the CPU cost. Fixed and CPU-only timing still perform the reads without serial waiting.
- Interrupt entry clears the preceding-load dependency. Guest resets discard timing tags without erasing accumulated statistics. A live checkpoint includes the pipeline, buffer order and time-slice remainder. Consecutive millisecond requests carry instruction-boundary overshoot forward. A deliberate instruction step or early stop starts a new duration from the new position.

### Limits

The two estimates are experiments. No physical reference establishes which profile is closest for the cluster. They do not reproduce branch prediction, speculative flash prefetch, multiple-master contention, ECC latency, full interrupt entry latency, DCU graphics bus contention or serializing instruction details. The CPU charges the instruction as a unit. Partial bus faults, dynamic clock changes mid-instruction and multiple register transfers can have more complex timing. See CPU-04, CLOCK-01, CLOCK-05 and CLOCK-06 in [the implementation register](restrictions.md).

## Measured effects

For the supplied PBL, installed AJ/RH pair, logical chip and [generated ABS messages](driving.md) under the [Unused slots profile](board_profiles.md) with I²C1 open, all three first-menu BMPs matched byte for byte. Differences in counters show why screenshots are insufficient to validate timing.

| Profile | Retirements to menu | Modeled ms | Scan | CAN1 overruns | Completed EEPROM writes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fixed | 49,779,614 | 3,125.612 | 87 | 40 | 2 |
| CPU estimate | 155,015,422 | 2,953.211 | 86 | 5 | 2 |
| Board estimate | 109,552,212 | 3,000.785 | 87 | 13 | 2 |

A second trial added 4,200 ms of idle and the three wheel taps `right,down,down`. The final Gauge Detail BMP also matched across all profiles. The two board-estimate runs measured 1.17× and 1.19× modeled time on this Apple Silicon host. CPU estimates measured 1.08× and 1.07×. Fixed measured 2.97× and 3.37×. This trial included command-line output observers. The [Mac window test](../full_emulator/macos/Tests/Smoke.swift) separately reached the live firmware menus, replayed a CAN peer reconnect and restored chip and processor observations on the board estimate.

The [CPU tests](../packages/e200/src/timing.rs), [flash tests](../packages/mpc5606s/src/flash/timing.rs), [session tests](../full_emulator/tests/session.rs) and [replay tests](../full_emulator/tests/replay.rs) check individual costs and hold timing choices constant while varying host slice length and decode policy.
