use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};

const DCU: u32 = 0xffe7c000;
const SOURCE: u32 = 0xc3fe0380;
const MODE: u32 = DCU + 0x1d0;
const INT: u32 = DCU + 0x1ec;
const MASK: u32 = DCU + 0x1f0;
const INTC: u32 = 0xfff48000;
const EOI: u32 = INTC + 24;

fn panel() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    // 16x4, 20 clocks per line, 8 lines per frame, 8 MHz pixels.
    // 160 reference ticks/line. VSYNC precedes two lines of back porch.
    for (a, v) in [
        (INTC, 1),
        (INTC + 8, 0),
        (SOURCE, 1 << 24),
        (DCU + 0x214, 1),
        (DCU + 0x1d8, 4 << 16 | 1),
        (DCU + 0x1dc, 1 << 22 | 2 << 11 | 1),
        (DCU + 0x1e0, 2 << 22 | 1 << 11 | 1),
        (DCU + 0x1e8, 2 << 16 | 0x780a),
        (MODE, 0x4001),
    ] {
        m.write(a, Word, v, 0).unwrap()
    }
    for n in [184, 186] {
        m.write(INTC + 64 + n, Byte, 5, 0).unwrap()
    }
    m
}

#[test]
fn raster_follows_programmed_edges_even_while_masked() {
    let mut m = panel();
    let t = m.raster().unwrap();
    assert_eq!(
        (t.source_hz, t.divisor, t.line_pixels, t.lines),
        (16_000_000, 2, 20, 8)
    );
    assert_eq!(t.refresh_hz(), 50000.0);
    for (at, flag) in [(320, 0x400), (800, 4), (960, 0x4000), (1120, 8), (1280, 1)] {
        assert_eq!(m.deadline(), at);
        assert!(!m.advance(at - 1).frame_due);
        assert_eq!(m.read(INT, Word, at - 1).unwrap(), 0);
        assert_eq!(m.advance(at).frame_due, flag == 0x4000);
        assert_eq!(m.read(INT, Word, at).unwrap(), flag);
        assert_eq!(m.interrupt(), None);
        m.write(INT, Word, flag, at).unwrap();
    }
    assert_eq!(m.deadline(), 1600)
}

#[test]
fn pending_status_drives_a_level_until_cleared_or_masked() {
    let mut m = panel();
    assert!(m.advance(1120).frame_due);
    assert_eq!(m.read(INT, Word, 1120).unwrap(), 0x440c);
    assert_eq!(m.interrupt(), None);
    m.write(MASK, Word, !0x4008, 1120).unwrap();
    assert_eq!(m.interrupt(), Some(184));
    m.write(INT, Word, 8, 1120).unwrap();
    m.write(EOI, Word, 0, 1120).unwrap();
    assert_eq!(m.interrupt(), Some(184));
    m.write(MASK, Word, u32::MAX, 1120).unwrap();
    m.write(EOI, Word, 0, 1120).unwrap();
    assert_eq!(m.interrupt(), None);
    m.write(INT, Word, 0x4000, 1120).unwrap();
    m.write(MASK, Word, !0x4008, 1120).unwrap();
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.read(INT, Word, 1120).unwrap(), 0x404)
}

#[test]
fn program_end_latches_the_descriptor_and_palette_until_next_frame() {
    let mut m = panel();
    for offset in [8, 0x2000] {
        m.write(DCU + offset, Word, 0x1234, 319).unwrap();
    }
    m.advance(320);
    for offset in [8, 0x2000] {
        m.write(DCU + offset, Word, 0x5678, 325).unwrap();
        assert_eq!(m.peek(DCU + offset, Word), Some(0x5678));
    }
    assert!(m.advance(960).frame_due);
    for offset in [8, 0x2000] {
        assert_eq!(m.scan_register(offset), 0x1234)
    }
    assert!(m.advance(2240).frame_due);
    for offset in [8, 0x2000] {
        assert_eq!(m.scan_register(offset), 0x5678)
    }
    assert_eq!(m.scan_register(0x4000), 0);
    assert_eq!(m.scan_register(3), 0)
}

#[test]
fn missing_clock_freezes_partial_line_and_divider_updates_at_frame_boundary() {
    let mut m = panel();
    m.write(SOURCE, Word, 3 << 24, 111).unwrap(); // PLL disabled
    assert_eq!(m.deadline(), u64::MAX);
    assert!(!m.advance(10111).frame_due);
    m.write(SOURCE, Word, 1 << 24, 10111).unwrap();
    assert_eq!(m.deadline(), 10320);
    m.write(DCU + 0x214, Word, 0xab00_0003, 10112).unwrap();
    assert_eq!(m.peek(DCU + 0x214, Word), Some(3));
    assert!(m.advance(11280).frame_due);
    assert_eq!(m.raster().unwrap().divisor, 4);
    assert_eq!(m.deadline(), 11280 + 640);
    m.advance(11920);
    m.write(MODE, Word, 0, 11921).unwrap();
    assert!(m.advance(13840).frame_due);
    assert_eq!(m.raster(), None);
    assert_eq!(m.deadline(), u64::MAX)
}

#[test]
fn zero_pulse_reports_parameter_error_without_an_invented_frame() {
    let mut m = panel();
    m.write(MODE, Word, 1 << 31, 0).unwrap();
    m.write(DCU + 0x230, Word, 0, 1).unwrap();
    m.write(DCU + 0x1dc, Word, 1 << 22 | 1, 1).unwrap();
    m.write(DCU + 0x1d8, Word, 0x040001, 1).unwrap();
    m.write(MODE, Word, 0x4001, 1).unwrap();
    assert_eq!(m.deadline(), u64::MAX);
    assert_eq!(m.read(DCU + 0x22c, Word, 2).unwrap(), 0x10000);
    assert_eq!(m.interrupt(), Some(186));
    m.write(DCU + 0x22c, Word, 0x10000, 2).unwrap();
    m.write(EOI, Word, 0, 2).unwrap();
    assert_eq!(m.interrupt(), None);
    m.write(DCU + 0x1dc, Word, 1 << 22 | 1 << 11 | 1, 2)
        .unwrap();
    assert!(m.deadline() < u64::MAX);
}

#[test]
fn register_holes_width_and_soft_lock_do_not_behave_as_scratch_ram() {
    let mut m = panel();
    for (offset, w) in [
        (0x2d0, Word),
        (0x320, Word),
        (0x1400, Word),
        (0x1d0, Half),
        (0x2000, Byte),
        (1, Word),
    ] {
        assert_eq!(
            m.write(DCU + offset, w, 42, 0).unwrap_err().kind,
            FaultKind::UnsupportedRegister
        );
        assert_eq!(
            m.read(DCU + offset, w, 0).unwrap_err().kind,
            FaultKind::UnsupportedRegister
        );
    }
    m.write(DCU + 0x304, Word, 0x88000000, 1).unwrap();
    m.write(DCU, Word, 8, 1).unwrap();
    m.write(DCU + 4, Word, 7, 1).unwrap();
    assert_eq!(m.read(DCU, Word, 1).unwrap(), 0);
    assert_eq!(m.read(DCU + 4, Word, 1).unwrap(), 7);
    m.write(DCU + 0x304, Word, 0x80000000, 2).unwrap();
    m.write(DCU, Word, 8, 2).unwrap();
    assert_eq!(m.read(DCU, Word, 2).unwrap(), 8);
    m.write(DCU + 0x30c, Word, 0x88000000, 2).unwrap();
    m.write(DCU + 0x300, Word, 0x80000000, 2).unwrap();
    m.write(DCU + 0x300, Word, 0, 2).unwrap();
    m.write(DCU + 0x30c, Word, 0x80000000, 2).unwrap();
    m.write(DCU + 0x1d8, Word, 0, 2).unwrap();
    assert_eq!(m.read(DCU + 0x1d8, Word, 2).unwrap(), 0x40001);
}

#[test]
fn width_errors_are_sticky_but_rechecked_for_each_scan() {
    let mut m = panel();
    // Room for a sixteen-pixel layer on the panel. A 4 bpp layer
    // programmed to 7 pixels cannot fill the final word.
    let base = DCU + 28 * 7;
    m.write(DCU + 0x230, Word, 0, 0).unwrap();
    m.write(base, Word, 1 << 16 | 7, 0).unwrap();
    m.write(base + 12, Word, 0x80020000, 0).unwrap();
    m.advance(320);
    assert_eq!(m.interrupt(), Some(186));
    assert_eq!(m.scan_invalid_layers(), 1 << 7);
    assert_eq!(m.read(DCU + 0x22c, Word, 320).unwrap(), 1 << 7);
    m.write(base, Word, 1 << 16 | 8, 321).unwrap();
    assert!(m.advance(960).frame_due);
    assert_eq!(m.scan_invalid_layers(), 1 << 7);
    m.advance(1600);
    assert_eq!(m.scan_invalid_layers(), 0);
    assert_eq!(m.read(DCU + 0x22c, Word, 1600).unwrap(), 1 << 7);
    m.write(DCU + 0x22c, Word, 1 << 7, 1600).unwrap();
    m.write(EOI, Word, 0, 1600).unwrap();
    assert_eq!(m.interrupt(), None)
}

#[test]
fn internal_tile_and_cursor_addresses_must_fit_their_respective_memories() {
    let mut m = panel();
    for (offset, v) in [
        (0, 2 << 16 | 16),
        (12, 0xe0000000 | (2048 - 31) << 4),
        (24, 2 << 16 | 1),
        (0x1c0, 1 << 16 | 2),
        (0x1c4, 15),
        (0x1c8, 1 << 31 | 0x123456),
    ] {
        m.write(DCU + offset, Word, v, 0).unwrap()
    }
    m.advance(320);
    assert_eq!(m.scan_invalid_layers(), 1);
    assert!(!m.scan_cursor_visible());
    assert_eq!(m.read(DCU + 0x22c, Word, 320).unwrap(), 0x40001);
    m.write(DCU + 12, Word, 0xe0000000 | (2048 - 32) << 4, 321)
        .unwrap();
    m.write(DCU + 0x1c4, Word, 14, 321).unwrap();
    m.advance(1600);
    assert_eq!(m.scan_invalid_layers(), 0);
    assert!(m.scan_cursor_visible());
}

#[test]
fn cursor_blink_is_driven_by_program_end_and_survives_snapshot() {
    let mut m = panel();
    for (offset, v) in [
        (0x1c0, 1 << 16 | 2),
        (0x1c8, 1 << 31),
        (0x1cc, 1 << 16 | 256 | 2),
    ] {
        m.write(DCU + offset, Word, v, 0).unwrap()
    }
    let mut restored = None;
    for (n, visible) in [true, true, false, true, true, false]
        .into_iter()
        .enumerate()
    {
        let at = 320 + n as u64 * 1280;
        m.advance(at);
        assert_eq!(m.scan_cursor_visible(), visible);
        if n == 1 {
            restored = Some(m.clone())
        }
    }
    let mut copy = restored.unwrap();
    copy.advance(2880);
    assert!(!copy.scan_cursor_visible());
}
