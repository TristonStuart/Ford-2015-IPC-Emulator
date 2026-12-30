# Code flash

The PBL and EXE fill a single 1 MiB code address space at startup. The MCU owns that space after loading. A guest store reaches a controller and requires an eligible command and sector. The source files never change. Use a [checkpoint](session.md) to keep a modified image and the exact pending controller state in the same process.

## What happens while code changes

The [sector map](../packages/mpc5606s/src/flash/layout.rs) follows [PXD10RM Table 17-1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=554). The controller names use the manual’s **array** numbering. For timing, the upper code controller is hardware bank 2. The [internal data array](data_flash.md) is bank 1.

| Array | Inclusive CPU addresses | Sector sizes in ascending order, KiB | When this array is busy |
| --- | --- | --- | --- |
| Code 0 | `0x000000–0x07ffff` | 32, 16, 16, 32, 32, 128, 128, 128 | Upper code and internal data can still be read |
| Code 1 | `0x080000–0x0fffff` | 128, 128, 128, 128 | Lower code and internal data can still be read |
| Data | `0x800000–0x80ffff` | 16, 16, 16, 16 | Both code banks can still be read |

1. Each [controller](../packages/mpc5606s/src/flash/sequencer.rs) tracks its volatile protection, address, two staged lanes, phase and due tick. A protected operation can complete without changing a cell. Check the protected count as well as status.
2. A falling DONE edge invalidates the affected bank’s timing tags on the next estimated access. [PFCR0](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=646) controls code read conflicts. PFCR1 serves data. Depending on that setting, a conflict returns a transfer error, holds the read or initiates an abort and retry. Enabled notifications reach ECSM and interrupt 9.
3. A [held CPU request](../packages/ipc_core/src/machine.rs) keeps its PC and retirement count. Timers, CAN and other devices can advance. A blocked DMA operand resumes independently. Decoding still fetches live bytes after release. The decoder cannot supply a stale instruction.
4. On completion, program changes one bits to zero. Requesting a zero-to-one transition records failure. Erase commits whole selected, writable sectors together. Erase can suspend. A program suspend bit reads back without pausing the command.
5. On reset, discard staged bytes and count any interrupted operation. Read the entry from the last committed image, at offset four for full reset or twelve bytes before the end for application-only. A damaged entry remains observable. No alternate image or boot mode is selected on failure.

## Observe or reuse

Inspect `machine.board().peripherals()` through `flash_phase(bank)`, `flash_activity(bank)`, `modifying_bank()` and `flash_due()`. A suspended erase has an owner and no deadline. The [Mac monitor](desktop.md#inspect-flash-activity), CLI and [session](session.md) report activity without reading a device register. `Board::peek` and DCU scanout use the committed data even during a pending command. A checkpoint shares storage until a controller changes the copy.

Run the tests without vehicle files.

```sh
cargo test --offline --locked -p mpc5606s --test code_flash
cargo test --offline --locked -p ipc_core --test flash
```

[Array tests](../packages/mpc5606s/tests/code_flash.rs) exercise each sector independently, protected ranges, wait and abort modes, DMA and conflicts between controllers. [Synthetic VLE programs](../packages/ipc_core/tests/flash.rs) place the next instruction in the busy bank, continue from the other bank, compare an interrupted entry with a committed one and trigger instruction-side transfer error handling.

## Evidence limits

[FLASH-01 through FLASH-03 and DFLASH-01 through DFLASH-06](restrictions.md) apply. A double word takes a nominal 22 µs. Erase uses 300, 400 or 800 ms according to sector size, summed over selected writable sectors. These are deterministic estimates from [MPC5606S flash characteristics](https://www.nxp.com/docs/en/data-sheet/MPC5606S.pdf#page=92). No bench measurement validates pulse timing or cell state after interruption. The emulator retains the last commit on interruption.

The three user images omit factory test cells, shadow metadata and ECC. The emulator starts with both protection maps set. A concurrent second modify is outside the specified operating sequence and produces an explicit coverage event. [External graphics flash](quadspi.md#external-array-and-write-timing) uses a separate device and serial command path. These tests establish virtual controller behavior only. Neither an OEM secondary bootloader transaction nor recovery of a physical cluster has been verified.
