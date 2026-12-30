# Peripheral clocks

The [mode controller](../packages/mpc5606s/src/mode_entry.rs) latches peripheral policy during a valid mode request. Changing a selection or a policy does not immediately change the running device. When the requested transition completes, ME_PS0 through ME_PS3 show the latched state. These masks appear with `--trace-clocks`, in the interactive session and through `Peripherals::peripheral_masks()`.

For peripheral number N, read the byte ME_PCTL[N] and select a run policy using its three low bits. The bit corresponding to the target mode in ME_RUN_PC[policy] requests a running clock. The status bit is bit N modulo 32, counted from the least significant end of word N divided by 32. Use `peripheral_active(N)` to inspect the latched policy for a mapped peripheral.

The cold board starts with the DRUN policies cleared. The bundled VLE fixture programs group zero for DRUN and explicitly requests a transition before using the panel. `Peripherals::from_drun` is a separate constructor for standalone components and tests that start with a preconfigured run group. It initializes the corresponding status registers. It is never selected by the boot path or by a file. A reset removes any preloaded policy.

## Devices and time

The [gate state](../packages/mpc5606s/src/gates.rs) translates active device cycles into [board deadlines](../packages/mpc5606s/src/scheduler.rs). A paused device retains its position. On resume only the remaining cycles are scheduled. There is no host timer and no delayed catch-up burst.

| PCTL | Device | Action in this model |
| --- | --- | --- |
| 4, 5, 10 | DSPI and QuadSPI | Freeze system-clocked SPI progress and separately timed serial flash commands. The direct DATA aperture remains readable. |
| 16, 17 | FlexCAN | Halt bit clock and timer. Other nodes continue to use the wire. A partial local frame is discarded. A pending transmit mailbox can re-arbitrate after resume. |
| 23 | DMA channel mux | Hold external hardware requests inactive. Software requests remain distinct. |
| 32 | ADC | Retain the phase of sampling or conversion. |
| 44–47 | I²C | Pause byte deadlines, gate the source requests to the mux. |
| 48, 49 | LINFlex | Require a clock for frame acceptance and baud reporting. |
| 56 | Gauge driver | Pause motor PWM reload and stall detection. |
| 60–63 | CAN sampler, segment LCD, sound, TFT controller | Pause device timing, including the color raster. |
| 72, 73 | eMIOS | Disconnect the corresponding auxiliary timer source. |
| 91, 92 | RTC/API and PIT | Pause the reference or system-clocked counter independently. |

The SIUL, WKPU and CMU selections have status bits. Pin levels and wake logic remain externally driven, and full clock monitor behavior is pending. STM, core clocks and the watchdog have separate clock paths. See MODE-02 and MODE-03 in [the ledger](restrictions.md). Gate changes occur at mode completion. Per-device stop handshakes, bus responses to a powered-down device and CPU low-power states remain unverified. Register accesses can stage work that has no timing progress until the relevant gate opens. Disabling a peripheral clock does not make an absent register valid.

## Startup evidence

With the current assumed oscillator, PBL-only, PBL plus AJ/RH and application-only AK/RJ each entered RUN0. All mapped run policies were enabled before the first disputed timer write in the application paths. The full reset reached the first RUN0 completion at tick 1,227,657 and the second at 3,443,145. An instruction-boundary clock trace reports these at ticks 1,227,664 and 3,443,148. Both showed ME_PS words `00830430 f103f001 18000330 00000100`. The first menu, CAN and PWM reports matched the earlier ungated run. This leaves the [strict reset discrepancy](emios.md) unresolved.

See PXD10RM [peripheral mapping](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=912), [transition sequence](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=947) and [peripheral clock gating](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=957). The [synthetic tests](../packages/mpc5606s/tests/gates.rs) cover cold reset, an interrupted frame, overlapping devices, pause/resume and checkpointing.
