//! Synthetic graphics array attached to the on-chip serial controller.
//! Timing in 64 MHz reference ticks with a 16 MHz serial source.
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};
use serial_nor::{Erase, Phase};
const Q: u32 = 0xfffa8000;
const SFAR: u32 = Q + 0x100;
const IC: u32 = Q + 0x104;
const TX: u32 = Q + 0x150;
const PUT: u32 = Q + 0x154;
const STATUS: u32 = Q + 0x15c;
const FLAGS: u32 = Q + 0x160;
const READY: u32 = 1 << 27;
const UNDERRUN: u32 = 1 << 26;
const BUSY: u32 = 3;
const RX: u32 = 0x87ff_fffc;
const PROGRAM: u64 = 44_800;
fn write(m: &mut Peripherals, a: u32, v: u32, at: u64) {
    m.write(a, Word, v, at).unwrap();
}
fn peek(m: &Peripherals, a: u32) -> u32 {
    m.peek(a, Word).unwrap()
}
fn board() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    write(&mut m, Q, 0x88, 0);
    m
}
fn enabled() -> Peripherals {
    let mut m = board();
    write(&mut m, IC, 6, 0);
    assert_eq!(m.deadline(), 32);
    m.advance(31);
    assert_eq!(m.graphics_device().status(), 0);
    m.advance(32);
    assert_eq!(m.graphics_device().status(), 2);
    write(&mut m, FLAGS, 1, 32);
    m
}

#[test]
fn serial_completion_precedes_the_last_cell_change_and_status_can_be_polled() {
    let mut m = enabled();
    write(&mut m, SFAR, 0x80001234, 32);
    write(&mut m, PUT, 0x01234567, 32);
    write(&mut m, PUT, 0x89abcd00, 32);
    assert_eq!(peek(&m, TX), 0x00080800);
    assert_eq!(peek(&m, PUT), 0);
    write(&mut m, IC, 7 << 16 | 2, 32);
    assert_eq!(m.deadline(), 160);
    m.advance(159);
    assert_eq!(peek(&m, TX), 0x00080800);
    m.advance(160);
    assert_eq!(peek(&m, TX), 0x00080400);
    m.advance(288);
    assert_eq!(peek(&m, TX), 0x00080000);
    let done = 384;
    m.advance(done - 1);
    assert_eq!(peek(&m, STATUS) & BUSY, 3);
    assert_eq!(m.graphics_device().status(), 2);
    m.advance(done);
    assert_eq!(peek(&m, STATUS) & BUSY, 0);
    assert_eq!(peek(&m, FLAGS) & 1, 1);
    assert_eq!(m.graphics_device().phase(), Phase::Program);
    assert_eq!(m.deadline(), done + PROGRAM);
    write(&mut m, IC, 0x10005, done);
    m.advance(done + 64);
    assert_eq!(m.serial_window(RX, Word), Some(3 << 24));
    write(&mut m, FLAGS, 1 << 16 | 1, done + 64);
    m.advance(done + PROGRAM - 1);
    assert_eq!(m.graphics_device().committed()[0x1234], 255);
    m.advance(done + PROGRAM);
    assert_eq!(m.graphics_device().status(), 0);
    assert_eq!(
        &m.graphics_device().committed()[0x1234..0x123c],
        &[1, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 255]
    );
    write(&mut m, IC, 7 << 16 | 3, done + PROGRAM);
    m.advance(done + PROGRAM + 352);
    assert_eq!(m.serial_window(RX, Word), Some(0x01234567));
    assert_eq!(
        m.graphics_device().activity().last_change,
        Some(done + PROGRAM)
    );
}
#[test]
fn a_short_transmit_reports_underrun_and_does_not_commit_staged_words() {
    let mut m = enabled();
    write(&mut m, PUT, 0x01020304, 32);
    write(&mut m, IC, 8 << 16 | 2, 32);
    m.advance(288);
    assert_eq!(peek(&m, FLAGS) & (READY | UNDERRUN | 1), UNDERRUN | 1);
    assert_eq!(m.quadspi_activity().underruns, 1);
    assert_eq!(m.graphics_device().phase(), Phase::Idle);
    assert_eq!(m.graphics_device().committed()[0], 255);
    write(&mut m, PUT, 123, 290);
    assert_eq!(m.quadspi_activity().rejected_tx_words, 1);
    write(&mut m, FLAGS, UNDERRUN | 1, 291);
    assert_eq!(peek(&m, FLAGS) & READY, 0);
    write(&mut m, Q, 0x888, 292);
    assert_eq!(peek(&m, TX), 0);
    assert_eq!(peek(&m, FLAGS) & READY, READY);
}
#[test]
fn pending_pulse_survives_mcu_reset_but_an_incomplete_command_does_not() {
    let mut m = enabled();
    write(&mut m, PUT, 0x0a1b2c3d, 32);
    write(&mut m, IC, 4 << 16 | 0x32, 32);
    m.advance(191);
    let mut abandoned = m.clone();
    abandoned.reset_at(ResetCause::Software, 191);
    m.advance(192);
    assert_eq!(m.graphics_device().deadline(), Some(192 + PROGRAM));
    let mut paused = m.clone();
    m.reset_at(ResetCause::WatchdogExpired, 195);
    assert_eq!(m.deadline(), 192 + PROGRAM);
    m.advance(192 + PROGRAM);
    abandoned.advance(192 + PROGRAM);
    assert_eq!(m.graphics_device().committed()[0], 0x0a);
    assert_eq!(abandoned.graphics_device().committed()[0], 255);
    assert_eq!(abandoned.quadspi_activity().interrupted, 1);
    assert_eq!(paused.graphics_device().committed()[0], 255);
    paused.advance(300 + PROGRAM);
    assert_eq!(
        paused.graphics_device().activity(),
        m.graphics_device().activity()
    );
}
#[test]
fn the_buffer_can_be_refilled_during_a_full_page_and_latches_wrap_once() {
    let mut m = enabled();
    for n in 0..15u32 {
        write(&mut m, PUT, n, 32)
    }
    assert_ne!(peek(&m, STATUS) & (1 << 27), 0);
    assert_eq!(peek(&m, FLAGS) & READY, 0);
    write(&mut m, PUT, u32::MAX, 32);
    assert_eq!(m.quadspi_activity().rejected_tx_words, 1);
    write(&mut m, IC, 256 << 16 | 2, 32);
    for n in 0..64 {
        let edge = 160 + n * 128;
        m.advance(edge);
        if n < 49 {
            write(&mut m, PUT, n as u32 + 15, edge)
        }
    }
    m.advance(160 + 64 * 128 + PROGRAM);
    assert_eq!(m.quadspi_activity().tx_buffered, 0);
    assert_eq!(peek(&m, TX), 256 << 16);
    for n in 0..64 {
        assert_eq!(
            &m.graphics_device().committed()[n * 4..n * 4 + 4],
            &(n as u32).to_be_bytes()
        )
    }
    assert_eq!(m.graphics_device().activity().programs, 1);
}

#[test]
fn sector_erase_requires_write_enable_and_changes_only_the_aligned_sector() {
    let mut m = board();
    assert!(m.attach_graphics(vec![0x16; 8192].into()));
    write(&mut m, SFAR, 0x1f11, 0);
    write(&mut m, IC, 0x20, 0);
    m.advance(128);
    assert_eq!(m.graphics_device().activity().ignored, 1);
    write(&mut m, IC, 6, 128);
    m.advance(160);
    write(&mut m, IC, 0x20, 160);
    m.advance(288);
    assert_eq!(m.graphics_device().phase(), Phase::Erase(Erase::Sector));
    let due = 288 + 45_000 * 64;
    assert_eq!(m.graphics_device().deadline(), Some(due));
    m.advance(due);
    assert_eq!(m.graphics_device().committed()[4095], 0x16);
    assert_eq!(m.graphics_device().committed()[4096], 255);
    assert_eq!(m.graphics_device().activity().changed_bytes, 4096);
}
