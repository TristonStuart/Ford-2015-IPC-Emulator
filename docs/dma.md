# DMA and I²C timing

The controller owns 16 channel descriptors. The board supplies memory through the same big-endian bus used by the CPU. Opening a request starts arbitration. It does not copy the whole region. Each data beat can become visible independently before the next firmware instruction. A software start services one minor loop. CITER requests further work via linking or a new hardware request. The major loop ends when CITER reaches zero.

## Follow one operation

1. [The engine](../packages/mpc5606s/src/dma.rs) checks software starts, ERQ and the channel multiplexer. It chooses a fixed priority or round-robin winner at a minor-loop boundary. A masked hardware request cannot block a software start.
2. [The descriptor](../packages/mpc5606s/src/dma/descriptor.rs) validates counts, widths and alignment. A bounded operand staging array assembles mixed-width reads and writes. Counts determine virtual runtime, not host allocation. The previous synchronous copy's 16 MiB host limit and nested-start rejection have been removed.
3. [Board::tick](../packages/ipc_core/src/fr33/mod.rs) drains the beats due at an instruction boundary. An unsupported register operation still reports a model gap. Mapped transfer errors and unmapped DMA transactions set DMA error state separately from CPU faults.
4. At minor-loop completion, update the live addresses, iteration count and optional links. Apply final address adjustments and restore BITER on major completion. Hold each enabled channel interrupt until its CINT command. A reset abandons in-flight data. A checkpoint preserves the operand staging array and all pending deadlines.

When embedding only `mpc5606s`, call `advance(now)` at the published deadline and poll `poll_dma(now)` until empty. Execute each returned `Beat` once, then call `complete_dma(result)` before polling again. The return type of `Peripherals::write` is now `Result<(), BusFault>`. Previous callers that performed the returned transfer synchronously need to move this work into their clock loop. The integrated `Machine` handles it for you.

### Device reads and the next deadline

A host using a cached event deadline can use [`Peripherals::read_scheduled`](../packages/mpc5606s/src/mmio.rs). It performs the read once. Inspect `value` for the bus result and refresh the deadline when `refresh_deadline` is set, including after a held access. The regular `read` method is still available when the caller already recalculates the deadline after each operation.

The [board](../packages/ipc_core/src/fr33/mod.rs) uses this signal for both ADC result groups, SPI FIFO pops, I²C data reads and accesses to an active flash bank. The hint is conservative. An empty FIFO read can request a refresh even when no event was canceled. [The board regression](../packages/ipc_core/src/fr33/deadlines.rs) reads a completed ADC result at tick 104 before DMA arbitration at tick 112. With read-to-clear enabled the obsolete arbitration deadline disappears immediately. A debugger peek leaves it intact.

## Descriptor reload and channel links

A major-loop transfer can set E_SG and supply a pointer in DLAST_SGA. The [reload path](../packages/mpc5606s/src/dma/reload.rs) uses eight word reads through the board bus. Payload writes and the old interrupt request precede the fetch. The controller installs the staged descriptor after the last read. A new START, an already pending request, or a major link then competes in arbitration. The pointer is never added as a destination adjustment.

The [DMAES fields](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=484) distinguish a count error (NCE, `0x08`), misaligned successor (SGE, `0x04`) and a failed source read (SBE, `0x02`). Scatter alignment is checked at the major boundary. A minor link mismatch is checked when that link would be serviced. See [dynamic link coherency](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=525). After DONE, software must clear that flag before setting the link or scatter bit.

[Ordered tests](../packages/mpc5606s/tests/dma.rs) cover cancellation, an invalid pointer, upper-layer errors, a checkpoint halfway through the descriptor, a major link and the final arbitration order. The [board test](../packages/ipc_core/tests/boot_paths.rs) executes synthetic guest stores into SRAM before loading the channel. DMA-06 identifies timing assumptions.

## Triggered requests and preemption

The [multiplexer](../packages/mpc5606s/src/dma/mux.rs) routes hardware levels separately from software starts. A periodic route on channels 0–3 waits for the matching PIT to expire while its peripheral is requesting service. A missed trigger deposits no credit. A withdrawn request drops the pending grant. A continuously high source can trigger a transfer once per timer period. Repeated expirations before acceptance coalesce. Channels 4–15 have no trigger inputs. See [the PIT mapping](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=456) and DMA-07.

| Source | Hardware condition |
| --- | --- |
| 1–6 | SPI transmit or receive requests, subject to the selected port mode. Serial flash DMA is incomplete. |
| 7–14 | I²C transmit and receive on the four ports. |
| 15–30, 31–38 | [eMIOS](emios.md) FLAG with both FEN and DMA. A hardware acknowledgement clears the requesting channel. The physical channel assignment is an assumption under EMIOS-07. |
| 51 | [ADC conversions](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=148). DMAE and DMAR1/2 select internal and external results on normal or injected chains. DCLR chooses acknowledgement or the corresponding data-register read. |
| 56–63 | Always-on sources in the chosen register map. |

In [fixed arbitration](../packages/mpc5606s/src/dma/arbitration.rs) the highest configured priority wins. A duplicate priority sets CPE on activation. An executing channel with ECP can yield between complete operand groups. A requester with DPA cannot preempt. The suspended channel resumes after one higher-priority minor loop and must finish another group before yielding again. Round-robin arbitration has no mid-loop handover. See [DCHPRI](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=496) and DMA-08. Use `drive_pin_at` when supplying timestamped pin changes directly to the peripheral package.

## I²C experiment

The optional [LED driver pair](lighting.md) models actual register behaviors at the same addresses as the original fixtures below. Compare the configurations with identical vehicle inputs.

Four master ports use prescaled nine-pulse byte intervals, interrupt status and separate DMA request lines. A transaction with an absent address gets a negative acknowledgement on the ninth clock. No external I²C chips have been identified on the physical board. The serial Microwire EEPROM is on its own GPIO connection.

Add `--i2c-device 1:60` to attach a **synthetic test fixture**. Repeat with `--i2c-device 1:61` to attach a second one. The port number is decimal and the seven-bit address hexadecimal. The fixture is a zero-filled 256-byte register file. Its first write byte selects an index and subsequent bytes advance it. Use `Machine::attach_i2c` with an explicit initial array for targeted tests. Never infer a slave part number from an address alone.

The reference AJ/RH compatibility run produced the following counts through the first populated LCD. Both device experiments preserved the same first BMP as the default.

| I²C1 fixtures | Starts | Bytes | NACKs |
| --- | ---: | ---: | ---: |
| None | 1,136 | 1,136 | 1,136 |
| 0x60 only | 1,131 | 9,797 | 565 |
| 0x60 and 0x61 | 1,130 | 18,441 | 0 |

With [generated ABS traffic](driving.md), both fixtures together gave 1,415 DMA transfers and three completed EEPROM writes at [scan 87](display.md). With neither fixture there were 286 transfers and two writes. Counts at a screen boundary depend on event order. They do not validate the external devices or their effects. Capture timing and independent hardware identification are still needed.

## Cancellation

The [two control strobes](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=481) act on the executing channel. An idle request clears immediately in this model. An active channel completes its current read/write group. CX then takes the normal minor-loop completion path. ECX instead latches the cancellation error and participates in the configured error interrupt. DMA-05 records the handling of mixed operand widths and overlapping cancel requests.

## Verification

The [ordered tests](../packages/mpc5606s/tests/dma.rs) cover arbitration, copy state, odd-width staging, minor links, error routing, reset, I²C acknowledgements and transfer handoff. The control path follows [PXD10RM chapter 13](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=454), [chapter 15](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=471) and [chapter 20](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=731). The [manual's timing examples](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=514) inform the model. See the [ledger](restrictions.md) for unmodeled contention and incomplete modes.
