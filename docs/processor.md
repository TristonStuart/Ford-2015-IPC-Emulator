# Processor package

[The e200 package](../packages/e200/src/lib.rs) interprets big-endian Power Architecture VLE instructions. It requires a [bus](../packages/e200/src/bus.rs) for fetches and data accesses. The package has no dependency on the FR33 board, desktop, CAN or a firmware image name.

## Find the relevant code

| Task | Start here |
| --- | --- |
| Fetch, decode, attempt a slot and decide whether it retired | [Processor](../packages/e200/src/processor.rs) |
| Check the opcode and map the operand fields | [VLE decoder](../packages/e200/src/decode.rs) |
| Evaluate a decoded operation and write registers | [Executor](../packages/e200/src/execute.rs) |
| Check carries, sticky overflow, signed results and shifts | [Integer unit](../packages/e200/src/alu.rs) and [registers](../packages/e200/src/registers.rs) |
| Check a split data access | [Ordered transfers](../packages/e200/src/transfer.rs) |
| Understand the vector and saved state | [Exception entry](../packages/e200/src/exceptions.rs) |
| Compare issue times | [Timing estimator](../packages/e200/src/timing.rs) and [timing assumptions](timing.md) |
| Check that modified code is fetched again | [Host decoding](../packages/e200/src/cache.rs) and [cache checks](performance.md#execution-paths) |

## Coverage relevant to firmware

- Short and long VLE integer operations, immediate forms, rotates, logical and arithmetic shifts, counts of leading zeros, sign extension, signed and unsigned multiply and divide. Undefined division remains a host stop.
- Signed and logical word and halfword comparison, CR field moves and logical operations, integer select, relative and register branches, decrement-and-branch, and branch-and-link. An untaken conditional branch with link still updates LR.
- Carrying and extended additions and subtractions use a separate unsigned carry out. Signed overflow updates OV only on overflow-enabled forms. SO stays set after a subsequent non-overflowing result. A record-form result updates CR0 after the XER effects. `mcrxr` transfers the high nibble to the selected condition field and clears it in XER.
- Byte, halfword and word loads and stores with selected indexed, immediate, update and byte-reversed forms. The data bus receives the active big-endian lanes. Byte reversal operates on the assembled value. Aligned multiple-register transfers are supported.
- Implemented register moves include LR, CTR, CR, XER, MSR, SRR0/1, CSRR0/1, DEAR, ESR, IVPR and MCSR. See [architectural exceptions](architecture.md#program-exceptions-and-system-calls) for saved PCs, privilege state and vector selection.

This is an implemented subset. Reserved encodings, all special registers, debug-unit behavior, synchronization timing and every alignment case have not been independently verified. An instruction the host cannot decode yields `UnknownInstruction`. The explicit illegal-instruction opcode instead enters the guest vector. Never count a successful screen or a decoder table size as instruction-set completeness.

## Held instructions

A held bus request keeps the PC at the unfinished instruction without increasing the retirement count. A new issue fetches current memory. Resuming an operand uses the original instruction bits and keeps the first timing estimate. The [transfer implementation](../packages/e200/src/transfer.rs) resumes split operands and multiple loads and stores at the first unaccepted lane or register. Interruption by reset discards pending state, including a half-fetched long instruction. An embedding host should offer interrupts at completed boundaries. The core does not queue requests offered during a held transfer. See [synthetic held-bus tests](../packages/e200/tests/held.rs).

## Repeatable instruction checks

Run `cargo test --offline --locked -p e200`. [The small RAM fixture](../packages/e200/tests/support/mod.rs) works with synthetic instructions. [Condition tests](../packages/e200/tests/conditions.rs) cover each logical truth table, CR aliases, compare fields, branch conditions and register selection. [Integer tests](../packages/e200/tests/arithmetic.rs) use widened reference arithmetic and cover word-boundary byte reversal. [Program](../packages/e200/tests/program.rs), [alignment](../packages/e200/tests/unaligned.rs) and [termination](../packages/e200/tests/termination.rs) cases examine the state before delivery and on return.

For a new instruction, verify its encoding in the [VLE manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf#page=141) and its register effects in the [Power Architecture EREF](https://community.nxp.com/pwmxy87654/attachments/pwmxy87654/mpc5xxx/9953/1/EREFRM_2-0.pdf#page=71). Test the effect and the state that must remain unchanged. Add a case for destination/source aliasing and a reserved encoding where applicable. Use a real image only as a separate local regression. No binary image belongs in the test tree.

## Register access and identity

The [SPR selector map](../packages/e200/src/spr.rs) uses the e200z0h profile in [PXD10RM chapter 14](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=468). The distinction between an absent selector and a supported but unmodeled facility affects what the guest sees.

| Operation | Behavior |
| --- | --- |
| Reserved selector | Enter the program exception. In problem state a privileged selector takes a privilege exception first. |
| Write a read-only register | Apply the same privilege check, then take the illegal instruction exception. No data change or retirement. |
| Access a known debug facility still outside coverage | Preserve the register number in a host model stop for an otherwise permitted reference. |
| Read PVR or SVR | Return an explicit experiment value. An absent value stops with `MissingIdentity`. |
| Read L1CFG0 or MMUCFG | Return the cacheless and null-MMU values defined by [the core manual](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=50). |
| Access DSRR0/1 | Read or write the debug save pair independently of HID0. With the debug APU enabled, `se_rfdi` uses this pair to return. |

The single-core PIR input defaults to zero. The optional CLI values `--pir`, `--pvr` and `--svr` use hexadecimal. On Mac, open **Firmware Profile → Timing and buses → Processor identity → Edit**. Supply only values appropriate to the board under test. A missing version is harmless until firmware attempts that read. An embedding host can supply `Identity` with `set_identity` and retry the instruction. Debug exception sources and comparator controls remain incomplete. See SPR-01 through SPR-03.

## Reservations

[Section 3.4 of the e200z0 manual](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=56) describes the reservation flag. `lwarx` sets it after a successful aligned word read. A completed `stwcx.` clears it and updates CR0. Without a reservation the conditional store does no data access and cannot take an alignment interrupt. The default implementation has no external address comparison. An embedding bus can implement `load_reserved` and `store_conditional` for its own external response. `clear_reservation` models the external clear input. The HID0 interrupt setting can also clear the flag on interrupt delivery. See CPU-06 and the [ordered transfer tests](../packages/e200/tests/atomics.rs).

## Reset classes

The core has separate power-on and functional reset entry points. `Processor::new` starts with zero in registers that have no defined power-on value. `Processor::functional_reset` preserves the general registers, CR, LR, CTR, IVPR, DEAR and the saved SRR, CSRR, DSRR and SPRG pairs. It clears MSR, ESR, XER, MCSR, PID, HID0/1, BUCSR, any checkstop latch and the per-core retirement count. The machine's total retirements and reference tick remain monotonic. See [e200z0RM Table 2-14](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=53) and RESET-04.

The board treats host, software and enabled checkstop resets as functional. Watchdog and standby wake reconstruct the core. Volatile state in other power domains follows separate rules. A ROM routine on physical hardware may modify retained registers before transferring to application flash. Each reset rereads the entry word in the committed [code array](code_flash.md) using the original boot mode. The input image remains unchanged.
