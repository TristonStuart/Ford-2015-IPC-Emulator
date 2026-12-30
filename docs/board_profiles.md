# Comparing register-map hypotheses

The regular reset and application-only boot paths are separate from the bus model. Choose one boot path and one bus model for each experiment. The same logic runs for every input file. Nothing changes the selection after a failure.

| GUI choice | CLI flag | Absent eMIOS slot | LINFlex1 slave filters | Other unsupported accesses |
| --- | --- | --- | --- | --- |
| Strict | default | Deliver transfer error | Stop as unmodeled | Stop |
| Unused slots | `--assume-unused-writes` | Record and discard regular slot writes. Reads keep strict behavior. | Record and discard aligned writes. Reads stop. | Stop |
| Compatibility | `--compat` | Count the transfer error, discard writes and return zero on reads | Count and use storage | Count and generally use storage, with exceptions in the [ledger](restrictions.md) |

The middle choice tests one **unconfirmed assumption**. It is useful when looking for the next unimplemented operation after the known register-map discrepancy. It is not evidence that a real controller ignores these writes.

## Why this experiment exists

The reference AJ initialization writes to both banks of timer channels, including absent registers, and to the second LINFlex filter bank. The [eMIOS notes](emios.md) explain the hardware manual’s transfer-error rule and the 206 eMIOS addresses. The [LINFlex register map](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=840) lists the identifier filters as absent on the second controller. Eleven further writes touch those registers. Some fields may still exist on the actual device. A different response may also be implemented in the peripheral bridge. Neither has been confirmed.

[Register dispatch](../packages/mpc5606s/src/mmio.rs) records every alternate acknowledgement using the `assumed_write` CSV kind. The scope is computed from the device layout in [eMIOS](../packages/mpc5606s/src/emios/mod.rs) and [LINFlex](../packages/mpc5606s/src/linflex.rs). The model does not inspect the instruction pointer, the stored value, any image labels or prior results. Reserved eMIOS offsets within a slot, unsupported access widths and unrelated registers are outside the exception.

## Repeat with local inputs

Use a fresh directory for reports. On each line replace the four filenames with your inputs.

```sh
cargo build --release --locked --offline
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --steps 2000000 --mmio-report strict.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --assume-unused-writes --until-screen --frame slots.bmp --mmio-report slots.csv
target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --compat --until-screen --frame compat.bmp --mmio-report compatibility.csv
```

The local FR33 run reached its first populated frame using Unused slots with 217 distinct assumed writes. There were no other fallback accesses on that run. The two images matched. The same test with the default Strict profile produced repeated checkstop resets at the first absent slot. This is a comparison of emulator outputs. It leaves the physical discrepancy unresolved.

## Device evidence

- The [RTC](../packages/mpc5606s/src/rtc.rs) models a free-running count, API cadence, rollover and compare interrupts. See [PXD10RM chapter 31](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1087).
- The [CAN sampler](../packages/mpc5606s/src/can_sampler.rs) uses the digital bus serialization and the programmed sampling divider. It can sample even when FlexCAN ignores a message. See [chapter 7](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=176).
- The [segment LCD](../packages/mpc5606s/src/lcd.rs) has separate control, RAM and frame timing. Its EOF flag never creates a color display scan. See [chapter 22](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=815).
- The [DSPI engines](../packages/mpc5606s/src/spi.rs) handle master words, FIFO status and interrupts. [QuadSPI](quadspi.md) adds serial flash timing, circular receive storage and DMA drain. The AHB receive window reads the actual buffered word after the transfer. See [chapter 11](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=288) and [chapter 30](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1031).

Run `cargo test --locked --offline -p mpc5606s --test auxiliary --test spi --test emios` to inspect ordered transitions and negative cases. Follow [the validation guide](validate_accuracy.md) before making any broader fidelity claim.
