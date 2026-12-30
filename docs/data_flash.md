# Internal data flash

The modeled MCU has one 64 KiB user data bank at `0x00800000`. Four independently selectable 16 KiB sectors share that bank. The external display resource image (`--data`), program image, serial EEPROM, and internal data bank are separate storage devices. The 64 KiB file contains only user data. No address needs to be prepended.

## Try a local copy

Use **Firmware Profile → Data flash** in the Mac app, or pass `--dflash` on the command line. A missing image starts erased. To take a new copy, choose **File → Save Virtual Data Flash** or specify a new output file.

```sh
cargo run --release --locked --offline -- --pbl pbl.bin --exe EXE.bin --data DATA.bin --dflash before.bin --run-ms 1000 --trace-regions --save-dflash after.bin
```

Use the same board and boot profile for both runs. A short strict boot can restart before the program uses this bank. Look at reset and access counts before interpreting an unchanged image. A selected source remains read-only on the host. A snapshot contains committed bytes only. Choose a checkpoint to preserve a staged, busy or suspended operation, including its deadline and controller state.

## How the model works

[The MCU flash device](../packages/mpc5606s/src/flash.rs) owns the bytes. The [sequencer](../packages/mpc5606s/src/flash/sequencer.rs) implements the timing and command states. It shares them across checkpoints until a mutation. Access through the guest bus goes through [the peripheral dispatcher](../packages/mpc5606s/src/mmio.rs). A board peek reads the last committed state without advancing clocks, consuming a flag or causing a read conflict.

| Event | What to observe |
| --- | --- |
| Aligned interlock store | Capture one double-word address. Following stores replace one of its 32-bit lanes. The committed array is unchanged. |
| Start | DONE falls. The scheduler receives a deadline in 64 MHz reference ticks. Polling registers never advances the controller. |
| Program | Change only ones to zeros. A request to set a zero back to one also clears PEG and records the aligned failure offset. |
| Erase | Affect only selected writable sectors. Both volatile lock maps are honored. Protected sectors count separately and can leave PEG set with no byte changed. |
| Busy-bank read | PFCR1 selects transfer error, wait, or abort and retry. Other peripherals still progress. The DMA engine keeps its pending operand. Enabled stall and abort notifications latch in ECSM_MIR and share vector 9 until explicitly cleared. |
| Suspend | Erase completion is delayed. After suspension, reads outside the targeted sectors are valid. Reads from a target sector are counted as indeterminate. |
| Reset or abort | Cancel the pending operation. A stale completion cannot change a later checkpoint. The emulator preserves the previous commit for a case where actual cells can be indeterminate. |

The default **22 µs** per double word and **300 ms** per writable sector use nominal [MPC5606S flash characteristics](https://www.nxp.com/docs/en/data-sheet/MPC5606S.pdf#page=92). The 30 µs suspend value is a maximum used as a deterministic delay. Compare the [array geometry](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=600), [module status](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=607), [operation descriptions](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=626) and [read-while-write response](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=658). The timing profiles for the CPU change instruction cost independently of these bank deadlines.

## Reuse and tests

Use `machine.board().peripherals().data_flash()` for the committed slice, `data_flash_phase()` and `data_flash_due()` for timing, and `data_flash_activity()` for aggregate counts. `Machine::waiting_for_bus()` distinguishes a pending read from standby. An embedded host can call `run_to_event` with a finite deadline and may see zero attempted instructions while devices progress. The [desktop-independent bench](../full_emulator/src/bench.rs) also continues vehicle and adapter sampling through a wait.

```sh
cargo test --locked --offline -p mpc5606s --test data_flash
cargo test --locked --offline -p ipc_core --test flash a_data_array_load
cargo test --locked --offline -p full_emulator --test session a_user_array_snapshot
```

A synthetic VLE program tests a held load while a CAN frame starts, then compares a completed copy with one reset during the operation. Separate controller tests cover sector selection, two independent locks, suspension, cancellation, a busy-bank read on each bridge path and DMA retry. Session tests cover byte order and one-shot export. See [the protocol](session.md).

## Evidence limits

No real internal data flash dump was supplied for this checkpoint. With a synthetic nonblank bank, the AJ/RH Unused slots run reached its first populated frame with zero CPU or DMA reads from this bank and 52,790 reads from the external graphics window. That result gives no evidence about stored record layouts, wear leveling, or whether other paths depend on this bank.

[DFLASH-01 through DFLASH-06](restrictions.md) identify assumptions at the relevant code sites. The initial locks follow erased nonvolatile defaults because test cells are absent. ECC, production test cells, wear and partial programming pulses remain open. For the two code controllers and the effect on instruction fetches see [code flash](code_flash.md). The separate [serial NOR](quadspi.md#external-array-and-write-timing) has its own command and cell deadlines.
