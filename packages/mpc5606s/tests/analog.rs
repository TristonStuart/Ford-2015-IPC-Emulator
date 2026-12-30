use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};
const ADC: u32 = 0xffe00000;
const DATA: u32 = ADC + 0x180;
const IMR: u32 = ADC + 0x20;
const WTISR: u32 = ADC + 0x30;
const WTIMR: u32 = ADC + 0x34;
const TRC: u32 = ADC + 0x50;
const THRHLR: u32 = ADC + 0x60;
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
fn watchdogs_latch_raw_samples_on_evaluation_and_route_their_own_interrupt() {
    let mut m = board();
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 64, Byte, 1, 0).unwrap();
    m.write(INTC + 64 + 62, Byte, 2, 0).unwrap();
    for n in 0..4 {
        assert_eq!(m.peek(THRHLR + 4 * n, Word), Some(1023 << 16));
        m.write(THRHLR + 4 * n, Word, (650 << 16) | 300, 0).unwrap();
        // Both monitors on channel 32 must see the same raw sample.
        let channel = [32, 33, 32, 34][n as usize];
        m.write(TRC + 4 * n, Word, 0x8000 | (n % 2) << 14 | channel, 0)
            .unwrap();
    }
    m.drive_analog(32, 299);
    m.drive_analog(33, 651);
    m.drive_analog(34, 299);
    m.write(MASK, Word, 7, 0).unwrap();
    m.write(ADC, Word, START | 1 << 30, 0).unwrap();
    m.advance(20);
    m.drive_analog(32, 800);
    m.advance(103);
    assert_eq!(m.peek(WTISR, Word), Some(0));
    m.advance(104);
    assert_eq!(m.peek(WTISR, Word), Some(0x05));
    assert_eq!(m.read(DATA, Word, 104).unwrap(), VALID | (299 << 6));
    m.advance(208);
    assert_eq!(m.peek(WTISR, Word), Some(0x25));
    m.advance(312);
    assert_eq!(m.peek(WTISR, Word), Some(0x2d));
    assert_eq!(m.interrupt(), None);
    m.write(WTIMR, Word, 0x20, 312).unwrap();
    assert_eq!(m.interrupt(), Some(64));
    m.write(WTISR, Word, 0x20, 312).unwrap();
    m.write(INTC + 24, Word, 0, 312).unwrap();
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.peek(WTISR, Word), Some(0xd));
    m.write(WTIMR, Word, u32::MAX, 312).unwrap();
    assert_eq!(m.peek(WTIMR, Word), Some(255));
    m.write(IMR, Word, 1, 312).unwrap();
    assert_eq!(m.interrupt(), Some(62));
    m.write(ADC + 0x10, Word, 1, 312).unwrap();
    m.write(INTC + 24, Word, 0, 312).unwrap();
    assert_eq!(m.interrupt(), Some(64));
}

#[test]
fn watchdog_uses_inclusive_bounds_and_keeps_both_directions_until_cleared() {
    let mut m = board();
    m.write(TRC, Word, 0x8020, 0).unwrap();
    m.write(THRHLR, Word, (600 << 16) | 200, 0).unwrap();
    m.write(ADC, Word, START | 1 << 29, 0).unwrap();
    for (i, (sample, flags)) in [(200, 0), (600, 0), (601, 0x10), (199, 0x11), (350, 0x11)]
        .into_iter()
        .enumerate()
    {
        m.drive_analog(32, sample);
        m.advance((i as u64 + 1) * 104);
        assert_eq!(m.peek(WTISR, Word), Some(flags));
        // Unread-result protection and the analog comparison are independent.
        assert_eq!(m.peek(DATA, Word), Some(VALID | 200));
    }
    m.write(WTISR, Word, 0xff, 520).unwrap();
    m.write(TRC, Word, 32, 520).unwrap();
    m.drive_analog(32, 0);
    m.advance(624);
    assert_eq!(m.peek(WTISR, Word), Some(0));
}

#[test]
fn reversed_thresholds_choose_low_first_and_mask_reserved_fields() {
    let mut m = board();
    m.write(TRC, Word, 0xffff_dfff & !0x7f | 32, 0).unwrap();
    assert_eq!(m.peek(TRC, Word), Some(0xc020));
    m.write(THRHLR, Word, 0xfc00_fc00 | (200 << 16) | 500, 0)
        .unwrap();
    assert_eq!(m.peek(THRHLR, Word), Some((200 << 16) | 500));
    m.drive_analog(32, 300);
    m.write(ADC, Word, START | 1 << 29, 0).unwrap();
    m.advance(104);
    assert_eq!(m.peek(WTISR, Word), Some(1));
    m.write(WTISR, Word, 1, 104).unwrap();
    m.drive_analog(32, 500);
    m.advance(208);
    assert_eq!(m.peek(WTISR, Word), Some(0x10));
}

#[test]
fn unsupported_adc_features_stop_without_claiming_valid_data() {
    let mut m = board();
    for (addr, v) in [
        (ADC + 0xac, 1 << 8), // External input 72 has no data register.
        (ADC + 0x4c, 1 << 8),
        (ADC, 1 << 22), // No external trigger for injected chains.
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

const MUX: u32 = 0xfffdc000;
const DMA: u32 = 0xfff44000;
const HRS: u32 = DMA + 52;
const TCD: u32 = DMA + 0x1000;

#[test]
fn dmae_selects_acknowledge_or_result_read_and_the_data_bus_sees_the_conversion() {
    use mpc5606s::Beat;
    for control in [1, 3] {
        let mut m = board();
        m.drive_analog(32, 725);
        m.write(ADC + 0x40, Word, control, 0).unwrap();
        m.write(ADC + 0x48, Word, 1, 0).unwrap();
        m.write(MUX, Byte, 128 | 51, 0).unwrap();
        for (i, v) in [DATA, 0x02020000, 4, 0, 0x40001000, 0x10000, 0, 0x10008]
            .into_iter()
            .enumerate()
        {
            m.write(TCD + 4 * i as u32, Word, v, 0).unwrap();
        }
        m.write(DMA + 24, Byte, 0, 0).unwrap();
        m.write(ADC, Word, START, 0).unwrap();
        // One host step spanning both the sample and conversion must
        // start arbitration at the completion edge, not the sample edge.
        let mut coarse = m.clone();
        coarse.advance(104);
        assert_eq!(coarse.deadline(), 112);
        assert_eq!(coarse.peek(HRS, Word), Some(1));
        m.advance(20);
        m.advance(103);
        assert_eq!(m.peek(HRS, Word), Some(0));
        m.advance(104);
        assert_eq!(m.peek(HRS, Word), Some(1));
        assert_eq!(m.peek(DATA, Word), Some(VALID | 725));
        assert_eq!(m.deadline(), 112);
        m.advance(112);
        assert_eq!(m.poll_dma(112), None);
        assert_eq!(m.peek(HRS, Word), Some(u32::from(control == 3)));
        m.advance(128);
        assert_eq!(
            m.poll_dma(128),
            Some(Beat::Read {
                address: DATA,
                width: Word
            })
        );
        let result = m.read(DATA, Word, 128);
        assert_eq!(m.peek(HRS, Word), Some(0));
        assert_eq!(m.peek(DATA, Word), Some(725));
        m.complete_dma(result).unwrap();
        assert_eq!(m.deadline(), 140);
        assert_eq!(
            m.poll_dma(140),
            Some(Beat::Write {
                address: 0x40001000,
                width: Word,
                value: VALID | 725
            })
        );
    }
}
#[test]
fn read_clear_only_releases_the_matching_selected_channels() {
    let mut m = board();
    m.write(ADC + 0x40, Word, 3, 0).unwrap();
    m.write(ADC + 0x48, Word, 5, 0).unwrap();
    m.write(MASK, Word, 7, 0).unwrap();
    m.write(MUX + 3, Byte, 128 | 51, 0).unwrap();
    m.write(ADC, Word, START, 0).unwrap();
    m.advance(312);
    assert_eq!(m.peek(HRS, Word), Some(8));
    for off in [4, 0] {
        m.read(DATA + off, Word, 312).unwrap();
        assert_eq!(m.peek(HRS, Word), Some(8));
    }
    m.read(DATA + 8, Word, 312).unwrap();
    assert_eq!(m.peek(HRS, Word), Some(0));
}
