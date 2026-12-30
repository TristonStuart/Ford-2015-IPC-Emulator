# Color display timing and scanout

The DCU drives the center TFT. The separate [segment LCD controller](../packages/mpc5606s/src/lcd.rs) and needle motors have independent clocks and registers. A desktop repaint cannot cause the CPU to receive a display interrupt.

## Trace a frame

1. The guest selects AC0 at CGM offset `0x380`. The [clock selector](../packages/mpc5606s/src/clocks.rs) considers source availability. A stopped clock pauses progress even partway through a line.
2. The [register module](../packages/mpc5606s/src/dcu/registers.rs) accepts aligned words in the DCU registers, cursor, gamma and CLUT regions. Unsupported addresses report the selected board coverage policy. Soft locks are write-enabled per field. The global hard lock freezes those settings.
3. The [raster](../packages/mpc5606s/src/dcu.rs) takes the active dimensions from DISP_SIZE, adds the pulse and two porches on each axis and divides the source by DIV_RATIO plus one. It schedules changes using integer arithmetic. Only the report uses rounded Hz.
4. PROG_END latches descriptors and the palette one line before active data. `Peripherals::scan_register` shows this snapshot. `peek` exposes the programming view, which can already differ. The [compositor](../packages/display/src/compositor.rs) samples system memory when the model signals DMA_TRANS_FINISH. Software changing a pointer after PROG_END affects the next scan.
5. VS_BLANK marks the front porch. VSYNC starts a new frame after this interval. The line threshold may signal earlier. All five events latch in INT_STATUS even when masked. Vector 184 stays asserted while an enabled flag remains set. Write ones to clear individual flags. Zero pulse widths or zero dimensions on enable report DISP_ERR on the separate parameter error line, vector 186.

The available [timing sources](https://www.manualslib.com/manual/1484408/Nxp-Semiconductors-Mpc5606s.html?page=192), [panel setup](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=407) and [flag descriptions](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=430) are from PXD10RM revision 1. The model uses the device profile as a working hypothesis.

## Check a run

The CLI prints a `Raster` line and the Mac hardware monitor shows the modeled rate alongside the scan count. The reference AJ program selected the primary PLL, a divide by seven, 480 × 272 visible pixels and these intervals.

| Axis | Active | Back porch | Pulse | Front porch | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Horizontal clocks | 480 | 111 | 5 | 2 | 598 |
| Vertical lines | 272 | 29 | 2 | 2 | 305 |

The calculation is 64,000,000 ÷ 7 ÷ 598 ÷ 305, about 50.1281 Hz. All inputs come from guest register writes and [board clock assumptions](restrictions.md). The [synthetic program](../full_emulator/src/synthetic.rs) instead selects the 16 MHz internal source divided by two and runs a one-layer test. Hardware color-bar mode uses the eight COLBAR registers, ignores the layer list and never satisfies the optional populated-layer condition.

## What needs hardware evidence

LCD-01 and LCD-04 in the [accuracy register](restrictions.md) describe timing and coverage. The model places the line threshold relative to blanking following section 12.5.1. The field table also mentions VSYNC. The reference images cannot resolve this discrepancy. The last fetch is estimated at the start of the last visible line. No output FIFO, contention, pixel-by-pixel memory fetch, external PDI input or calibrated panel response is present. An image match cannot validate sync timing, tearing, dropped frames or brightness.

The [raster tests](../packages/mpc5606s/tests/raster.rs) exercise small panels with exact deadlines, masked events, source loss, reset, latches and protected registers. The [pixel tests](../packages/display/tests/pixels.rs) exercise the compositor without a CPU or vehicle.

## Pixel path

The [layer validator](../packages/mpc5606s/src/dcu/validation.rs) flags unaligned layer widths, unsupported encodings, internal tiles exceeding the CLUT and invalid cursor geometry at PROG_END. A parameter error interrupt can remain pending after a valid replacement is programmed. The next scan uses the corrected descriptor regardless of that sticky flag. A cleared error flag does not repair an invalid descriptor.

The [layer reader](../packages/display/src/compositor.rs) accepts a `Scanout` object. An application can implement this small interface with a register snapshot and slices of addressable memory, with no emulator or GUI dependency. The current selection mask suppresses invalid layers, and the cursor blink state counts guest refreshes. Layer 0 has highest priority. When enough planes overlap to fill the blend stack, its bottom plane is opaque.

| Encoding | Data |
| --- | --- |
| 0–3 | 1, 2, 4 and 8 bits per pixel indexing the selected CLUT |
| 4–6 | RGB565, RGB888 and ARGB8888 |
| 7–8 | 4-bit or 8-bit coverage between two layer colors, or a foreground-only mask |
| 9–10 | Signed 4-bit or 8-bit luminance added to the underlying color with saturation |
| 11–12 | ARGB1555 and ARGB4444 |
| Direct internal tile | Repeated RGB words from the CLUT at the descriptor’s offset. No external pointer required. |

See the [blend operations](../packages/display/src/blend.rs), [cursor and output tables](../packages/display/src/panel.rs) and [synthetic pixel examples](../packages/display/tests/layers.rs). The reference is [PXD10RM sections 12.4.5–12.4.8](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=412). Exposure of the full DISP_SIZE field range does not establish the electrical limits of a panel. There is no host resolution cap below that field range.

### Assumptions to verify

- Packed pixels are read starting with the low bits in a byte. This produced coherent text on the local images. The column order of the preliminary manual's packed-pixel tables is ambiguous. Signed positioning and 16-bit color promotion also need a known-pixel capture.
- The controller equations shift the weighted sum right eight and add one. The implementation handles fully clear and opaque alpha as exact endpoints. Pixel alpha multiplied by layer alpha is rounded to the nearest byte. Reserved AB=3 uses the register description’s unblended setting. Clocked FIFO errors, safety signatures and electrical inversion timing have no pixel-level validation.
- The cursor starts its on interval at the first latch and restarts after a blink-setting change. An empty period displays continuously. A partly off-screen cursor is hidden. The output stage applies the cursor before gamma and then applies NEG. Color-bar test mode reads its own colors directly.
- Changing the rounding from division by 255 altered 2,594 pixels of the reference menu, 4,511 in Gauge Detail, 4,029 in Track Apps, 943 in Driver Assist and 2,677 in the application-only VBF menu. In each case the largest change per component was one out of 255. The old and new runs agreed byte-for-byte on the corresponding CAN and PWM reports. These are regression comparisons between models.
