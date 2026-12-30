# eMIOS, sound and the startup transfer error

The FR33 board currently uses the MPC5606S register map as a working hypothesis. These notes separate what the local application wrote, how that device is documented and how the emulator responds. We have no physical measurement of these signals or of the response to the disputed writes.

## Why strict mode restarts

The local AJ application writes the global registers of both eMIOS modules, then initializes six register offsets in each of 28 slots per module. The first slot write is a word store of zero to `0xC3FA0020`, at PC `0x000884EE`. Offset `0x20` would be channel 0 register A. No read or test of a known firmware address is involved in classifying this access.

The [MPC5606S manual, §9.1](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=235) describes channels 8–23 on module 0 and 16–23 on module 1. [Section 9.4.1](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=243) specifies a transfer error for an access to an absent channel, absent register or reserved address. The selected profile therefore predicts the following through the first menu.

| Reason | Writes | Basis |
| --- | ---: | --- |
| eMIOS0 slots 0–7 and 24–27 | 72 | 12 slots × 6 offsets |
| eMIOS1 slots 0–15 and 24–27 | 120 | 20 slots × 6 offsets |
| eMIOS0 channels 9–15, B and CNT | 14 | Optional register presence inferred from channel capabilities. See EMIOS-02. |
| Total | 206 | All were writes in this run. |

In **strict mode** the first error follows 635,791 retired instructions in the current timed model. A [guest-reset stop](debugger.md) retains the attempted PC in history. The offending store does not retire. With MSR[EE] and MSR[ME] both clear the modeled CPU enters checkstop. RGM_FERD defaults to zero, so the board sets F_CHKSTOP and restarts the PBL. Within two million execution slots AJ reaches this same write three times. This outcome depends on the assumed bus response. The actual cluster reaches its LCD, which leaves a concrete discrepancy to investigate. See [processor and reset behavior](architecture.md#peripheral-access-outcomes).

In **compatibility mode** the host records the transfer error, ignores the write and returns zero for a read. It never allocates a working timer or a storage register for the missing slot. This is a deliberate experiment behavior documented as BUS-02 in the [ledger](restrictions.md). Changing the input image, access value or instruction address does not exempt it from the same handling.

The [Unused slots experiment](board_profiles.md) accepts only regular absent-register writes without allocating register storage. A successful menu in either experiment cannot validate this policy. The next useful physical evidence would be the board's controller marking and mask revision, followed by an independent observation of normal startup around peripheral initialization. A verified variant belongs in the board profile with its own tests.

### Clock and bridge checks

The [run policy observations](clocks.md#startup-evidence) show both timer clocks enabled before the contested operation. A disabled clock does not account for this behavior in the selected model. [PXD10RM §28.2.1.1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=991) describes a hard-wired bridge without buffered peripheral writes. The current model therefore has no posted-write queue that could be used to explain away the error. This still leaves the actual chip revision, bridge termination and the presence of individual registers to verify.

### Reproduce the failing store

Use PBL reset, the AJ executable, RH graphics and the logical EEPROM with Strict and the normal virtual vehicle. The [first-reset case](../example_assets/scenarios/first-reset.ipc) observes the instruction before execution, then allows one slot. There is no address test in the CPU or in the device response. This is a revision-specific debugger test.

```sh
for timing in fixed core board
do
    target/release/full_emulator --pbl pbl.bin --exe EXE.bin --data DATA.bin --eeprom-logical eeprom.bin --timing "$timing" --scenario example_assets/scenarios/first-reset.ipc
done
```

| Timing | 64 MHz reference tick before the access | Retired instructions |
| --- | ---: | ---: |
| Fixed | 3,463,904 | 635,791 |
| Core | 2,644,547 | 1,558,060 |
| Board | 2,682,316 | 1,198,611 |

Each run stopped at `0x884EE` with `r6 = 0xC3FA0020`, `r7 = 0`, and zero in MSR, HID0 and HID1. The instruction attempts to store r7 through r6. The register contents matter here. In particular, MSR enables neither external interrupts nor machine checks. Given a precise error response, [e200z0RM §5.7.2.2](https://www.elektronikjk.com/elementy_czynne/IC/E200Z0.pdf#page=94) predicts a checkstop. Each run resumed at `0x8` without retiring the store. The model charges no reset delay. Its immediate restart is visible in the tick comparison.

A second observation used `peripheral_active` and passive `Board::peek` at these boundaries. Both PCTL gates (72 and 73) were open. MCR, GFLAG, OUDIS and UCDIS all read zero on both banks. The counters have yet to start. [RGM_FERD](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1102) was zero, so checkstop reset was enabled. The functional reset status changed from `0x0000` to `0x0008`. The destructive status remained `0x8000`. The [device observer](debugger.md#device-registers) now lets the scenario check these peripheral values directly.

I found no entry changing the absent-channel response in the published [1M25V revision 7](https://www.nxp.com/docs/en/errata/MPC5606S1M25V.pdf#page=2) or [2M25V revision 2](https://www.nxp.com/docs/en/errata/MPC5606S2M25V.pdf) errata. Issues involving PWM reload, rollover and pin flags do not establish a different bus response. Neither the physical mask nor the response at this address is known. This leaves the decision between Strict and [Unused slots](board_profiles.md) independent of the timing choice.

## Shutdown writes

A buffered period write updates B2. B1 remains the active period until a transfer at the appropriate boundary. See [table 9-13](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=243) and [OPWFMB timing](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=261). A zero or one in active B1 has unpredictable behavior. An invalid initial period stops as unsupported. If an invalid shadow value is actually loaded later, the model stops the affected counter at its previous level and reports it through `invalid_pwm_reloads()`, the CLI and `invalidPWM` in a session. That is the model choice EMIOS-06.

During AJ/RH key-off, the guest stops both global clocks, clears the shadow periods of nine channels and switches each to GPIO before any new period can load. The previous code checked B2 at the write and incorrectly stopped at channel 18. The new model reaches the subsequent DMA cancel and standby request without an invalid B1 load.

## Reading a run

Use the [local comparison commands](validate_accuracy.md#local-board-comparison). Add `--pwm-report pwm.csv` and `--mmio-report accesses.csv`. Both output paths must be new.

- The MMIO CSV preserves `address,reads,writes` as the first three columns and adds `kind,first_tick`. Use `kind` to distinguish `transfer_error` from `unmodeled`. Sort numerically on `first_tick` for the earliest encounter. Counts persist across controller resets. The file is an aggregate, so it cannot reconstruct the order of every access.
- The PWM CSV includes one row per channel in buffered width and frequency mode at capture time. `active_a` and `active_b` are the live duty and period comparators. `pending_a` and `pending_b` are the pending software values. A mismatch can be normal while waiting for the period boundary or while updates are held.
- `source_hz` is the oscillator or PLL rate before division, zero if the counter is stopped. `divisor` includes source, auxiliary, module and channel dividers. For steady PWM, frequency is source Hz divided by the divisor and active B. `nominal_high_pct` uses the ratio A/B, clamped to one, and accounts for output polarity. At 0% or 100% the counter still runs while the output may be constant. A forced match can shorten a cycle.
- `edges` counts output transitions. `periods` counts natural period completions. Both counts restart on peripheral reset. `level` is the internal digital output, `status` includes the sticky flags, and `pads` lists direct SIUL routes at capture. An empty pad field can still indicate an internally connected signal.
- The SGL console line reports the control register, digital output edge count, accumulated high time in reference ticks, and selected output pads. The model ends at the logic line. There is no audio file, analog speaker model or playback.

At the first AJ menu nine channels were in mode `0x5A`. The two inputs to the sound mixer had no direct eMIOS pad selected.

| Module / channel | A | B | Divider | Nominal rate | Nominal high |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 / 21 | 5,772 | 11,545 | 10 | 554.353 Hz | 49.996% |
| 1 / 18 | 5 | 1,000 | 1 | 64,000 Hz | 0.500% |

The guest's SGL selection was `0xA00A0005`. Mux inputs 5 and 10 select those channels, their levels are combined with logical AND, and the SIUL pin configuration selects sound on pad 40. The rates are calculated from the modeled 64 MHz source. They do not identify the audible warning or establish its actual pitch or loudness.

## Code and checks

| Component | Ownership |
| --- | --- |
| [Clock inputs](../packages/mpc5606s/src/clocks.rs) | CGM auxiliary source, availability, divider enable and ratio. See [chapter 8](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=193). |
| [Banks](../packages/mpc5606s/src/emios/mod.rs) | Register selection, shared flags and IRQ vectors, update masks, gates and deadlines. |
| [Channel](../packages/mpc5606s/src/emios/channel.rs) | GPIO and OPWFMB, output polarity, natural and forced matches, buffered registers and sticky status. See [§9.5.1.1.5](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=260). |
| [Routing](../packages/mpc5606s/src/emios/pins.rs) | Separate SIUL input selectors and output assignments. See [table 37-12](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1209). |
| [SGL](../packages/mpc5606s/src/sgl.rs) | Internal PWM routing, duration, periodic gate, completion status and vector 183. See [chapter 33](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=1115). |

Run `cargo test --offline --locked --workspace --test emios --test sound --test boot_paths`. The [waveform tests](../packages/mpc5606s/tests/emios.rs) compare programmed outputs against a tick-by-tick calculation. The [mixer tests](../packages/mpc5606s/tests/sound.rs) check coincident edges, duration and masks. A [synthetic VLE program](../packages/ipc_core/tests/boot_paths.rs) generates pulses shorter than one instruction. It checks the accumulated signal even when every CPU-boundary observation reads low.

## DMA requests

The [channel control register](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=246) selects whether an enabled flag drives the interrupt line or a DMA request. The [timer banks](../packages/mpc5606s/src/emios/mod.rs) map implemented channels in order onto request slots 15–30 and 31–38. This is the EMIOS-07 assumption. The [DMA mux](dma.md#triggered-requests-and-preemption) controls when the requesting device is acknowledged. Taking the request clears the flag without acknowledging a sibling interrupt or creating a PWM transition.
