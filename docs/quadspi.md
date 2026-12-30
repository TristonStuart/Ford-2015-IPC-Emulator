# QuadSPI graphics storage

The working profile has a 16 MiB graphics resource array. The input file, register commands and memory-mapped window refer to the same bytes. The MCU status register command and a read of a graphic are different transactions.

## Register commands and drain behavior

The [command engine](../packages/mpc5606s/src/quadspi.rs) models selected reads in serial flash mode. [Transfer](../packages/mpc5606s/src/quadspi/transfer.rs) counts serial edges from the instruction code, addressing, data lanes, dummy period and number of bytes. A transfer has a cumulative deadline for each word. The clock gate pauses remaining work. The controller samples the frequency at command issue. Direct command counts are independent of host refresh rate.

| Event | Result |
| --- | --- |
| Four data bytes arrive, or the read reaches its shorter tail | Put one big-endian word in the next physical receive register. Update the byte fill level, full and not-empty status, RBDF and its enabled request lines. |
| CPU reads the drain window | Return the head word. Only a subsequent flag write removes that word. An empty window reads zero in this model. |
| CPU reads an individual data register | Return that physical slot without moving the read pointer. |
| DMA reads a word at the drain address with RBDDE enabled | Return the same head and advance the pointer automatically. Source 6 is shared with conventional QuadSPI receive. |
| All requested data arrived | Release IP busy and set TFF. Unread words are still available. A later command can append to the buffer. |
| A word arrives with the buffer full | Terminate the current command, latch RBOF and TFF and keep the previous unread words. |
| Processor or controller reset | Drop pending reads and clear the buffer. The external graphics image remains attached. |

The [circular buffer](../packages/mpc5606s/src/quadspi/rx.rs) contains 15 physical words. The byte count in an ordinary read command can exceed the 60-byte capacity. The next data word must have space when it arrives. At most one final partial word belongs to each command. In this model its remaining low bytes read zero, the byte fill level counts the useful data and RDCTR advances by four on a successful pop.

Read the register descriptions in [PXD10RM 30.4.3](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1034), [host reads](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1062), [DMA usage](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1075) and [command option widths](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1078). [Table 13-4](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=454) assigns the receive request. The [Winbond reference](https://files.waveshare.com/upload/4/46/W25Q128fv.pdf#page=38) is a comparison for read timings. It does not establish the fitted chip or its operating clock.

## Memory-mapped bursts

Select **Board estimate** or `--timing board` for the [AHB read path](../packages/mpc5606s/src/quadspi/ahb.rs). The CPU and DMA read bytes through the same committed backing array as in the other profiles. Admission now depends on the serial command and burst size in the guest’s ACR. The register accepts a size in words, from 1 through 16. A hit in the currently loaded part of the line can complete immediately. A request in the unfilled part waits for its word. A miss starts at the requested aligned word.

A register command already in progress holds a mapped read. Conversely, an IP command during a mapped burst sets the collision flag and leaves the burst in place. A different mapped address can replace the unused tail. The model latches one completed response per master so a CPU and DMA request can finish across such a replacement. See [PXD10RM 30.5.3.3](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1062), [command arbitration](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1075) and the [ordered bus tests](../packages/mpc5606s/tests/graphics.rs).

The [firmware integration tests](../packages/ipc_core/tests/flash.rs) deliberately use a one-word buffer and a split load. A retry of the first accepted lane at every miss would loop forever. CPU-07 keeps that lane while the second word is fetched. A disabled clock with an outstanding read yields `Progress::WaitingForClock` for an instruction-only bench. Finite time runs still advance other devices. The session reports `busClockStopped`. A direct write to the active serial aperture instead produces a guest transfer error under [PXD10RM 30.4.4.1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1042).

With the installed AJ/RH pair, the original PBL, logical EEPROM, Unused slots and open I²C1, AJ wrote `0x40EB` into ACR. The first populated screen used 1,059 bursts of 64 bytes. The CPU completed 643 reads and DMA completed 52,147. Each read is a bus beat, not necessarily one full word. CPU and DMA respectively waited on 84 and 2,454 requests. Waits were 3,192 and 46,817 reference ticks. The resulting menu matched the prior image exactly and arrived one scan later under this [timing estimate](timing.md#measured-effects).

A memory peek never fills the line. The host compositor continues to read committed bytes without simulating DCU bus load. An unsupported ARIC, missing serial clock source or invalid burst size reports a coverage gap in strict mode. Clock frequency is sampled at the start of a burst. Physical contention and exact sampling latency remain open.

## External array and write timing

The [serial_nor crate](../packages/serial_nor/src/lib.rs) owns the cells. It is independent of the MCU and takes timestamps in caller-supplied ticks. The FR33 board initializes a 16 MiB user array from the chosen DATA image. Missing bytes start erased. The stored image, pending page latch and busy deadline belong to the current virtual device. Guest writes never edit an input file. A fresh process reloads the initially selected bytes.

There are two completion boundaries. The [transmit engine](../packages/mpc5606s/src/quadspi/tx.rs) first finishes the serial command and sets the controller’s transfer flag. If the chip accepted the operation, its BUSY indication then stays asserted until the device deadline. Firmware can read status in that interval. A serial completion alone cannot establish that the cells changed. The [hardware monitor](desktop.md) reports accepted operations, ignored commands and underruns when present. [Event history](debugger.md#event-history) can record the graphics phase changes.

| Condition | Behavior in this model |
| --- | --- |
| Device idle, write latch clear | Ignore a modification and count the ignored command. |
| Page accepted | Stage up to 256 distinct lanes. Addressing wraps within the same page. A later byte replaces an earlier staged lane. Only one-to-zero transitions can change committed cells. |
| Sector or block accepted | Align the start to the selected region. At completion set all selected bytes to their erased value. Bulk erase covers the complete virtual user array. |
| Device already busy | Allow status polling. Ignore a later modifying command sampled during the pulse. Ordinary data reads expose the most recent committed bytes, and a counter marks those overlaps. |
| Transmit FIFO starves | Terminate the controller command, set the underrun and completion flags, and prevent a partial page commit. Clearing the lost-data flag alone leaves the transmit FIFO halted. |
| Reset before the command is fully sent | Discard the incomplete transaction. The attached chip remains powered. |
| Reset or standby after chip acceptance | Keep the operation and its absolute deadline. Pending work survives MCU clock gating. A checkpoint can retain the earlier view while a different branch commits. |

The write latch starts clear. An accepted pulse clears it on completion. The controller models normal and quad data lanes, 15 queued transmit words, big-endian short tails, a wrapping transmit count and refilling during a page. The [MCU reference](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1065) describes buffer operation. For comparison, the [Winbond W25Q128FV description](https://files.waveshare.com/upload/4/46/W25Q128fv.pdf#page=51) covers page wrapping and busy behavior. Its [timing table](https://files.waveshare.com/upload/4/46/W25Q128fv.pdf#page=87) gives different erase times for different packages. The provisional defaults use 700 µs per page, 45 ms for 4 KiB, 120 ms for 32 KiB, 150 ms for 64 KiB and 40 s for the complete array.

These are provisional defaults. The fitted part has not been identified. The image lacks protection settings and device metadata. The observer does not infer private chip state from user graphics. Status writes, factory cells, erase suspend, power loss and partial pulse effects are outside the model. See NOR-01 through NOR-04 in the [ledger](restrictions.md).

Run the [device checks](../packages/serial_nor/tests/device.rs), [controller integration](../packages/mpc5606s/tests/serial_nor.rs) and [VLE board test](../packages/ipc_core/tests/flash.rs) with synthetic inputs.

```sh
cargo test --offline --locked -p serial_nor
cargo test --offline --locked -p mpc5606s --test serial_nor
cargo test --offline --locked -p ipc_core --test flash the_cpu_display
```

## Inspect and verify

`Peripherals::quadspi_activity()` counts commands, bytes, CPU flag pops, DMA pops, overflows and interruptions. A passive read through `serial_window` never consumes the head. An embedding board must use `serial_dma_window` on DMA reads before dispatching other addresses. See [the FR33 bus](../packages/ipc_core/src/fr33/mod.rs).

```sh
cargo test --offline --locked -p mpc5606s --test quadspi --test spi --test gates
cargo test --offline --locked -p ipc_core --test flash guest_configured_quadspi
```

The [controller tests](../packages/mpc5606s/tests/quadspi.rs) include a 275-byte read with 69 DMA transfers, a checkpoint at 120 bytes, single, dual and quad lane timing, and two outcomes at the exact overflow boundary. In a separate [VLE program](../packages/ipc_core/tests/flash.rs) the guest enables clocks and configures a transfer from the graphics array into SRAM. In the local AJ/RH first-screen run, one explicit status command returned one byte. The 52,790 direct graphics reads were a separate path. The startup run alone therefore does not test the long serial command path.

## Coverage

See QSPI-01 through QSPI-05 in the [ledger](restrictions.md). The controller implements selected instructions for a provisional Winbond profile. Device identification, continuous-read changes, protection and status writes, external power loss, physical line delays and complete bus contention are unverified or missing. The host has no path from a displayed graphic back to the controller.
