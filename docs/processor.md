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

## Repeatable instruction checks

Run `cargo test --offline --locked -p e200`. [The small RAM fixture](../packages/e200/tests/support/mod.rs) works with synthetic instructions. [Condition tests](../packages/e200/tests/conditions.rs) cover each logical truth table, CR aliases, compare fields, branch conditions and register selection. [Integer tests](../packages/e200/tests/arithmetic.rs) use widened reference arithmetic and cover word-boundary byte reversal. [Program](../packages/e200/tests/program.rs), [alignment](../packages/e200/tests/unaligned.rs) and [termination](../packages/e200/tests/termination.rs) cases examine the state before delivery and on return.

For a new instruction, verify its encoding in the [VLE manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf#page=141) and its register effects in the [Power Architecture EREF](https://community.nxp.com/pwmxy87654/attachments/pwmxy87654/mpc5xxx/9953/1/EREFRM_2-0.pdf#page=71). Test the effect and the state that must remain unchanged. Add a case for destination/source aliasing and a reserved encoding where applicable. Use a real image only as a separate local regression. No binary image belongs in the test tree.

## Reset classes

The core has separate power-on and functional reset entry points. `Processor::new` starts with zero in registers that have no defined power-on value. `Processor::functional_reset` preserves the general registers, CR, LR, CTR, IVPR, DEAR and the saved SRR and CSRR pairs. It clears MSR, ESR, XER, MCSR, any checkstop latch and the per-core retirement count. The machine's total retirements and reference tick remain monotonic. See [e200z0RM Table 2-14](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=53) and RESET-04.

The board treats host, software and enabled checkstop resets as functional. Watchdog and standby wake reconstruct the core. Volatile state in other power domains follows separate rules. A ROM routine on physical hardware may modify retained registers before transferring to application flash.
