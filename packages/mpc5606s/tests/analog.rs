use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};
const ADC: u32 = 0xffe00000;
const DATA: u32 = ADC + 0x180;
const IMR: u32 = ADC + 0x20;
const MASK: u32 = ADC + 0xa8;
const START: u32 = 1 << 24;
const VALID: u32 = 1 << 19;
const INTC: u32 = 0xfff48000;
fn board() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    assert_eq!(m.peek(ADC + 4, Word), Some(1));
    m.write(ADC, Word, 0, 0).unwrap();
    m.write(MASK, Word, 1, 0).unwrap();
    m
}
#[test]
fn data_appears_only_after_conversion_and_reads_consume_validity() {
    let mut m = board();
    assert!(m.drive_analog(32, 100));
    assert!(!m.drive_analog(32, 1024));
    assert!(!m.drive_analog(42, 300));
    m.write(ADC, Word, START, 0).unwrap();
    // Reset timing gives 2.5 ADC periods of sampling, then evaluation.
    // 13 ADC periods at half of 16 MHz take 104 reference ticks.
    assert_eq!(m.peek(ADC + 4, Word), Some(START | (32 << 9) | 4));
    assert_eq!(m.deadline(), 20);
    m.advance(19);
    assert!(m.drive_analog(32, 321));
    m.advance(20);
    assert_eq!(m.peek(ADC + 4, Word), Some(START | (32 << 9) | 6));
    assert!(m.drive_analog(32, 400));
    assert_eq!(m.deadline(), 104);
    m.advance(103);
    assert_eq!(m.read(DATA, Word, 103).unwrap(), 0);
    m.advance(104);
    assert_eq!(m.peek(ADC + 4, Word), Some(0));
    assert_eq!(m.peek(DATA, Word), Some(VALID | 321));
    assert_eq!(m.read(DATA, Word, 104).unwrap(), VALID | 321);
    assert_eq!(m.read(DATA, Word, 104).unwrap(), 321);
}
#[test]
fn scan_protects_unread_results_and_can_overwrite_when_enabled() {
    let mut m = board();
    m.drive_analog(32, 100);
    m.write(ADC, Word, START | 1 << 29, 0).unwrap();
    m.advance(104);
    m.drive_analog(32, 250);
    m.advance(208);
    assert_eq!(m.peek(DATA, Word), Some(VALID | 100));
    // Clearing START terminates after the current chain.
    m.write(ADC, Word, 1 << 31 | 1 << 30 | 1 << 29, 208)
        .unwrap();
    m.advance(312);
    assert_eq!(m.peek(ADC + 4, Word), Some(0));
    assert_eq!(
        m.read(DATA, Word, 312).unwrap(),
        VALID | (1 << 18) | (250 << 6)
    );
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn noncontiguous_chain_completes_in_order_and_asserts_end_interrupt() {
    let mut m = board();
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 62, Byte, 1, 0).unwrap();
    m.write(IMR, Word, 1, 0).unwrap();
    m.write(MASK, Word, 5, 0).unwrap();
    m.write(ADC + 0x98, Word, 0x8608, 0).unwrap();
    m.write(ADC, Word, START, 0).unwrap();
    m.advance(304);
    assert_eq!(m.peek(ADC + 0x18, Word), Some(1));
    assert_eq!(m.peek(ADC + 0x10, Word), Some(2));
    assert_eq!(m.interrupt(), None);
    m.advance(608);
    assert_eq!(m.peek(ADC + 0x18, Word), Some(5));
    assert_eq!(m.peek(ADC + 0x10, Word), Some(3));
    assert_eq!(m.interrupt(), Some(62));
    m.write(ADC + 0x10, Word, 1, 608).unwrap();
    m.write(ADC + 0x18, Word, 4, 608).unwrap();
    assert_eq!(m.peek(ADC + 0x10, Word), Some(2));
    assert_eq!(m.peek(ADC + 0x18, Word), Some(1));
}
#[test]
fn unsupported_adc_features_stop_without_claiming_valid_data() {
    let mut m = board();
    for (addr, v) in [
        (ADC + 0xac, 1),
        (ADC + 0x40, 1),
        (ADC, 1 << 20),
        (ADC + 0x98, 0),
    ] {
        assert_eq!(
            m.write(addr, Word, v, 0).err().unwrap().kind,
            FaultKind::UnsupportedRegister
        );
    }
    assert_eq!(m.peek(DATA, Word), Some(0));
    assert_eq!(m.peek(ADC + 0x98, Word), Some(0x203));
    assert_eq!(m.unmodeled.len(), 4);
}
#[test]
fn pit_channel_three_has_a_separate_interrupt_from_adc() {
    let mut m = board();
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    for n in [62, 127] {
        m.write(INTC + 64 + n, Byte, 1, 0).unwrap();
    }
    m.write(0xc3ff0000, Word, 0, 0).unwrap();
    m.write(0xc3ff0130, Word, 9, 0).unwrap();
    m.write(0xc3ff0138, Word, 3, 0).unwrap();
    m.advance(40);
    assert_eq!(m.interrupt(), Some(127));
}
