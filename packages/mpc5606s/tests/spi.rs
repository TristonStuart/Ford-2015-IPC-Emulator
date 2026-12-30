use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals, ResetCause};
use std::sync::Arc;
const SPI: u32 = 0xfff90000;
const FLASH: u32 = 0xfffa8000;
const WINDOW: u32 = 0x87ff_fffc;
const INTC: u32 = 0xfff48000;
fn setup(vector: u32) -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + vector, Byte, 4, 0).unwrap();
    m
}
#[test]
fn spi_shift_completion_sets_flags_count_and_interrupt() {
    let mut m = setup(78);
    assert_eq!(m.peek(SPI, Word), Some(0x4001));
    assert!(m.spi_input(0, 0x5a3c));
    m.write(SPI + 12, Word, 7 << 27, 0).unwrap();
    m.write(SPI + 48, Word, 1 << 17, 0).unwrap();
    m.write(SPI, Word, 1 << 31, 0).unwrap();
    m.write(SPI + 52, Word, 0x100a5, 0).unwrap();
    // Eight bits, prescaler 2, baud divisor 2, four ticks per clock.
    assert_eq!(m.deadline(), 128);
    m.advance(127);
    assert_eq!(m.interrupt(), None);
    m.advance(128);
    assert_eq!(m.interrupt(), Some(78));
    assert_eq!(m.peek(SPI + 8, Word), Some(1 << 16));
    assert_eq!(m.peek(SPI + 56, Word), Some(0x3c));
    assert_eq!(m.read(SPI + 56, Word, 128).unwrap(), 0x3c);
    assert_eq!(m.peek(SPI + 56, Word), Some(0));
    let activity = m.spi_activity(0).unwrap();
    assert_eq!(
        (
            activity.completed,
            activity.last_select,
            activity.last_output
        ),
        (1, 1, 0xa5)
    );
    m.write(SPI + 44, Word, 1 << 17, 128).unwrap();
    m.write(INTC + 24, Word, 0, 128).unwrap();
    assert_eq!(m.interrupt(), None);
}
#[test]
fn other_bank_stays_stopped_and_eoq_holds_a_queued_word() {
    let mut m = setup(75);
    m.write(SPI, Word, 0x80000001, 0).unwrap();
    m.write(SPI + 52, Word, 1 << 27 | 15, 0).unwrap();
    m.write(SPI + 52, Word, 21, 0).unwrap();
    assert_eq!(m.deadline(), u64::MAX);
    m.write(SPI, Word, 0x80000000, 0).unwrap();
    m.advance(1024);
    assert_eq!(m.spi_activity(0).unwrap().completed, 1);
    assert_eq!(m.deadline(), u64::MAX);
    m.write(SPI + 44, Word, 1 << 28, 1024).unwrap();
    m.advance(1280);
    assert_eq!(m.spi_activity(0).unwrap().completed, 2);
    assert_eq!(m.spi_activity(1).unwrap().completed, 0);
}
#[test]
fn quad_status_is_unavailable_until_guest_command_finishes() {
    let mut m = setup(204);
    m.write(FLASH, Word, 0x88, 0).unwrap();
    m.write(FLASH + 0x164, Word, 1, 0).unwrap();
    assert_eq!(m.serial_window(WINDOW, Word), Some(0));
    m.write(FLASH + 0x104, Word, 0x10035, 0).unwrap();
    assert_eq!(m.peek(FLASH + 0x15c, Word), Some(3));
    assert_eq!(m.deadline(), 64);
    m.advance(63);
    assert_eq!(m.serial_window(WINDOW, Word), Some(0));
    assert_eq!(m.interrupt(), None);
    m.advance(64);
    assert_eq!(m.interrupt(), Some(204));
    assert_eq!(m.serial_window(WINDOW, Word), Some(0x02000000));
    assert_eq!(m.read(FLASH + 0x15c, Word, 64).unwrap(), 0x10000);
    m.write(FLASH + 0x160, Word, 0x10001, 64).unwrap();
    assert_eq!(m.serial_window(WINDOW, Word), Some(0));
    assert_eq!(m.read(FLASH + 0x15c, Word, 64).unwrap(), 0);
}
#[test]
fn serial_and_direct_reads_share_the_supplied_data_and_word_order() {
    let mut m = setup(205);
    let data: Arc<[u8]> = Arc::from([0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0x6f, 0x7a, 0x8b]);
    m.attach_graphics(data);
    for time in [0, 1000] {
        if time != 0 {
            // A reset removed the prior run policy. Explicitly clock
            // the flash command engine before issuing another transfer.
            m.write(0xc3fdc080, Word, 8, time - 2).unwrap();
            m.write(0xc3fdc004, Word, 0x30005af0, time - 2).unwrap();
            m.write(0xc3fdc004, Word, 0x3000a50f, time - 2).unwrap();
            m.advance(time - 1);
        }
        m.write(FLASH, Word, 0x88, time).unwrap();
        m.write(FLASH + 0x100, Word, 1, time).unwrap();
        m.write(FLASH + 0x104, Word, 0x70003, time).unwrap();
        m.advance(time + 352);
        assert_eq!(m.serial_window(WINDOW, Word), Some(0x2b3c4d5e));
        assert_eq!(m.serial_window(WINDOW + 1, Byte), Some(0x3c));
        assert_eq!(m.read(FLASH + 0x110, Word, time + 352).unwrap(), 0x2b3c4d5e);
        m.write(FLASH + 0x160, Word, 0x10000, time + 352).unwrap();
        assert_eq!(m.serial_window(WINDOW, Word), Some(0x6f7a8b00));
        m.reset_at(ResetCause::Host, time + 400);
        assert_eq!(m.serial_window(WINDOW, Word), Some(0));
    }
}
#[test]
fn overlapping_command_sets_collision_and_unknown_code_stops() {
    let mut m = setup(206);
    m.write(FLASH, Word, 0x88, 0).unwrap();
    m.write(FLASH + 0x104, Word, 0x10035, 0).unwrap();
    m.write(FLASH + 0x104, Word, 0x10005, 10).unwrap();
    assert_ne!(m.peek(FLASH + 0x160, Word).unwrap() & 0x40, 0);
    assert_eq!(m.peek(FLASH + 0x104, Word), Some(0x10035));
    m.advance(64);
    let e = m.write(FLASH + 0x104, Word, 0x10000, 68).unwrap_err();
    assert_eq!(e.kind, FaultKind::UnsupportedRegister);
    assert_eq!(m.deadline(), u64::MAX);
}
