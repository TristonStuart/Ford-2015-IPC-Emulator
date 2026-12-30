# QuadSPI graphics reads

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

## Inspect and verify

`Peripherals::quadspi_activity()` counts commands, bytes, CPU flag pops, DMA pops, overflows and interruptions. A passive read through `serial_window` never consumes the head. An embedding board must use `serial_dma_window` on DMA reads before dispatching other addresses. See [the FR33 bus](../packages/ipc_core/src/fr33/mod.rs).

```sh
cargo test --offline --locked -p mpc5606s --test quadspi --test spi --test gates
cargo test --offline --locked -p ipc_core --test flash guest_configured_quadspi
```

The [controller tests](../packages/mpc5606s/tests/quadspi.rs) include a 275-byte read with 69 DMA transfers, a checkpoint at 120 bytes, single, dual and quad lane timing, and two outcomes at the exact overflow boundary. In a separate [VLE program](../packages/ipc_core/tests/flash.rs) the guest enables clocks and configures a transfer from the graphics array into SRAM. In the local AJ/RH first-screen run, one explicit status command returned one byte. The 52,790 direct graphics reads were a separate path. The startup run alone therefore does not test the long serial command path.

## Coverage

See QSPI-01 through QSPI-04 in the [ledger](restrictions.md). The controller implements the status and read subset for a provisional Winbond profile. Device identification, continuous-read changes, physical line delays, shared-bus contention and modification of external data remain unverified or missing. The host has no path from a displayed graphic back to the controller.
