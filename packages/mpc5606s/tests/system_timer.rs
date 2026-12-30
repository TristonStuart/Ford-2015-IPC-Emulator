use e200::Width::*;
use mpc5606s::{Coverage, Peripherals};
const STM: u32 = 0xfff3c000;
const CH: u32 = STM + 16;
const INTC: u32 = 0xfff48000;
#[test]
fn prescaled_counter_keeps_count_across_stop_and_divisor_change() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(STM, Word, 0x301, 0).unwrap();
    assert_eq!(m.peek_at(STM + 4, Word, 31), Some(1));
    assert_eq!(m.read(STM + 4, Word, 31).unwrap(), 1);
    m.write(STM, Word, 0x300, 32).unwrap();
    assert_eq!(m.read(STM + 4, Word, 1000).unwrap(), 2);
    m.write(STM, Word, 0x101, 1000).unwrap();
    assert_eq!(m.read(STM + 4, Word, 1008).unwrap(), 3);
    m.write(STM, Word, 1, 1008).unwrap();
    assert_eq!(m.read(STM + 4, Word, 1020).unwrap(), 6);
}
#[test]
fn enabled_channels_match_across_wrap_and_clear_independently() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(STM + 4, Word, u32::MAX - 1, 0).unwrap();
    for (i, val) in [u32::MAX, 0, 0, 2].into_iter().enumerate() {
        let a = CH + 16 * i as u32;
        m.write(INTC + 64 + 30 + i as u32, Byte, 4, 0).unwrap();
        m.write(a + 8, Word, val, 0).unwrap();
        m.write(a, Word, 1, 0).unwrap();
    }
    m.write(STM, Word, 0x101, 0).unwrap();
    assert_eq!(m.deadline(), 8);
    m.advance(7);
    assert_eq!(m.interrupt(), None);
    for (i, now) in [8, 16, 16, 32].into_iter().enumerate() {
        let a = CH + 16 * i as u32;
        m.advance(now);
        assert_eq!(m.interrupt(), Some(30 + i as u16));
        m.write(a + 4, Word, 0, now).unwrap();
        assert_eq!(m.peek(a + 4, Word), Some(1));
        m.write(a + 4, Word, 1, now).unwrap();
        assert_eq!(m.peek(a + 4, Word), Some(0));
        m.write(INTC + 24, Word, 0, now).unwrap();
    }
    assert_eq!(m.read(STM + 4, Word, 32).unwrap(), 2);
    assert_eq!(m.deadline(), 8 + (1u64 << 32) * 8);
}
#[test]
fn changing_compare_mid_interval_keeps_prescaler_phase_and_can_cancel() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(STM, Word, 0x301, 0).unwrap();
    m.write(CH + 8, Word, 5, 4).unwrap();
    m.write(CH, Word, 1, 4).unwrap();
    assert_eq!(m.deadline(), 80);
    m.write(CH + 8, Word, 3, 12).unwrap();
    assert_eq!(m.deadline(), 48);
    m.write(CH, Word, 0, 44).unwrap();
    m.advance(80);
    assert_eq!(m.peek(CH + 4, Word), Some(0));
    assert!(m.read(CH + 12, Word, 80).is_err());
}
