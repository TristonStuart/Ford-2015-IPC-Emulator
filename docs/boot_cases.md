# Boot paths and missing inputs

The host does not decide whether a guest should boot. A blank LCD, an active PBL, a checkstop reset and a model stop are different outcomes. The [image loader](load_firmware.md) verifies the selected container and places its bytes in memory. A successful import says nothing about subsequent execution.

## Measure where execution went

Use `--trace-regions` for a passive count of attempted instruction starts, retired instructions and transitions into each range. The first and last observed addresses include reference timestamps. A single entry can encompass many instructions. Repeated visits to SRAM are commonplace on the reference PBL. They do not by themselves establish that an SBL is running.

| Report row | PC range |
| --- | --- |
| PBL | 0x00000000–0x00007FFF |
| Application | 0x00008000–0x000FFFFF |
| SRAM | 0x40000000–0x4000BFFF |
| BootWindow | 0xFFFFC000–0xFFFFFFFF, regardless of whether bytes were supplied |
| Other | Any remaining attempted start, including an invalid reset vector |

The [classifier](../full_emulator/src/regions.rs) is a host label. The [counter](../packages/debugger/src/regions.rs) receives the index, PC, tick and retirement status. Neither is called by the CPU. The report counts CPU and DMA reads of internal data flash and the direct external DATA window separately. Those counts exclude opcode fetches, display reads, observer peeks and serial flash commands. A count of zero alone says nothing about every other program path.

```sh
# Strict start with no application
cargo run --release -- --pbl pbl.bin --trace-regions --steps 16000000

# Full reset with unzipped distribution files
cargo run --release -- --pbl pbl.bin --exe EXE.vbf --data DATA.vbf --as-built IPC.abt --trace-regions --steps 64000000

# Explicitly different experiment, no PBL
cargo run --release -- --application-only --exe EXE.vbf --data DATA.vbf --as-built IPC.abt --assume-unused-writes --trace-regions --until-screen
```

For comparison of equal time windows use the [session protocol](session.md) with `run 4000`. The `--steps` budget counts execution slots and may represent a different duration after a clock change or a reset. Use [host stops](debugger.md) to inspect an earlier boundary.

## Local comparison

The table describes one local set of user-supplied files. Internal data flash was absent. All runs began on a fresh virtual board, normally with the parked vehicle, [ABS speed and switch inputs](driving.md) and I²C1 open. A session sampled four modeled seconds before a separate 200 ms Tester Present observation via the virtual adapter. The counts in the table precede that request. "Unused" is the [Unused slots experiment](board_profiles.md). "Application" in the retirements column means the application flash address range.

| Images and inputs | Path | Application retirements | LCD scans | EEPROM reads / writes | Reply |
| --- | --- | ---: | ---: | ---: | --- |
| PBL alone | Strict | 0 | 0 | 0 / 0 | Yes |
| PBL, RH DATA and logical chip, EXE absent | Strict | 0 | 0 | 0 / 0 | Yes |
| PBL, AJ/RH and logical chip | Strict | 16,367,368 | 0 | 0 / 0 | None observed |
| Same images, crystal absent | Strict | 0 | 0 | 0 / 0 | None observed |
| PBL, AJ/RH and logical chip | Unused | 63,356,300 | 130 | 715 / 2 | Yes |
| Same images, no virtual vehicle | Unused | 63,356,300 | 130 | 715 / 2 | Yes |
| PBL, AJ/RH and erased chip | Unused | 63,356,300 | 126 | 1,091 / 73 | Yes |
| PBL, AJ/RH and As-Built | Unused | 63,356,300 | 126 | 1,091 / 61 | Yes |
| PBL, AK/RJ VBF and logical chip | Unused | 0 | 0 | 0 / 0 | Yes |
| PBL, AK/RJ VBF and As-Built | Unused | 0 | 0 | 0 / 0 | Yes |
| AK/RJ VBF and As-Built | Application only, Unused | 63,122,364 | 125 | 1,091 / 61 | Yes |
| PBL, AJ and logical chip, DATA absent | Unused | 21,611,351 | 0 | 715 / 2 | Host stopped early |

The early model stop occurred after 1,390.941 ms at a halfword read from 0xFFFFFFFF. The emulator had supplied erased bytes for the absent graphics image. The original model classified the whole read as unmapped. [Split transfer handling](architecture.md#scalar-and-multiple-transfers) now reports MissingImage on the first byte, which belongs to the [unconfirmed upper boot window](load_firmware.md#optional-mcu-boot-memory). No conclusion about physical recovery or communications after that point is possible. In the strict AJ/RH case the guest experienced 73 [modeled checkstop resets](emios.md). A reply outside the observation window was not tested. A single benign exchange cannot establish support for other services.

### Distribution VBF versus installed bytes

Use [distribution-pbl.ipc](../example_assets/scenarios/distribution-pbl.ipc) with a fresh output directory. Keep the default vehicle and add `--trace-regions` to expose the software region counts. Replace the two ZIP paths with VBF paths to compare the containers.

```sh
target/release/full_emulator --pbl pbl.bin --exe EXE.ZIP --data DATA.ZIP --eeprom-logical eeprom.bin --trace-regions --scenario example_assets/scenarios/distribution-pbl.ipc --artifacts distribution-run
```

The first capture precedes the in-process adapter request. Inspect `attempts1` and `retired1` for application activity, `retired0` for PBL code, `retired2` for SRAM and `GATE_CAN1` for the controller clock. A subsequent positive reply demonstrates activity on this one request. A different PBL or application that starts normally should fail this particular regression.

The tested AK EXE and RJ DATA passed their container checksums. With the supplied PBL and logical chip, a longer **strict** run reached 120,000 modeled milliseconds. It retired 1,159,302,266 instructions from the PBL range and 760,467,549 from SRAM. No fetch entered application flash. No LCD scan, virtual EEPROM transaction, unknown MMIO operation or reset was recorded. A separate session at the same duration answered Tester Present. The application-only path reached a menu. These observations do not identify the cause or prove how any hardware revision treats this combination. No boot metadata was synthesized or transferred between images.

The AJ/RH Unused slots run entered the application once. Through the first populated menu it made 52,790 direct external DATA reads and no internal data flash reads under the stated counting rules. Earlier PBL samples, missing input runs and the two VBF paths were repeated with region observation off. Their reported instruction counts, PC, clock, CAN counters, display scan counts, EEPROM counts, stops and test response classifications agreed.
