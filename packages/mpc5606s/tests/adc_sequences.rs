//! PXD10RM §5.3.1. Times below are 64 MHz reference ticks. Each
//! unmodified channel takes 104 ticks at the reset ADC clock and CTR.
use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals};

const MCR: u32 = 0xffe00000;
const MSR: u32 = MCR + 4;
const ISR: u32 = MCR + 0x10;
const CEOC1: u32 = MCR + 0x18;
const CEOC2: u32 = MCR + 0x1c;
const IMR: u32 = MCR + 0x20;
const MASK: u32 = MCR + 0xa8;
const JMASK: u32 = MCR + 0xb8;
const DATA: u32 = MCR + 0x180;
const EXTERNAL: u32 = MCR + 0x200;
const START: u32 = 1 << 24;
const SCAN: u32 = 1 << 29;
const JSTART: u32 = 1 << 20;
const JABORT: u32 = 1 << 23;
const ABORT: u32 = 1 << 6;
const ABORT_CHAIN: u32 = 1 << 7;
const VALID: u32 = 1 << 19;
const INJECTED: u32 = 1 << 16;
const INTC: u32 = 0xfff48000;
const HRS: u32 = 0xfff44034;
const DMAMUX: u32 = 0xfffdc000;

fn board(normal: u32, injected: u32) -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(MCR, Word, 0, 0).unwrap();
    m.write(MASK, Word, normal, 0).unwrap();
    m.write(JMASK, Word, injected, 0).unwrap();
    m
}

#[test]
fn injection_restarts_the_interrupted_channel_and_keeps_completed_results() {
    let mut m = board(0b111, 0b11000);
    for n in 32..=36 {
        assert!(m.drive_analog(n, n.into()));
    }
    m.write(MCR, Word, START, 0).unwrap();
    m.advance(124); // Channel 32 done, 33 sampled.
    assert_eq!(m.peek(DATA, Word), Some(VALID | 32));
    assert_eq!(m.peek(MSR, Word), Some(START | 33 << 9 | 6));
    m.write(ISR, Word, 15, 124).unwrap();
    m.write(MCR, Word, JSTART, 124).unwrap();
    assert_eq!(m.peek(MCR, Word), Some(0));
    assert_eq!(m.peek(MSR, Word), Some(START | JSTART | 35 << 9 | 4));
    for a in [MASK, JMASK] {
        assert_eq!(
            m.write(a, Word, 0, 124).unwrap_err().kind,
            FaultKind::UnsupportedRegister
        );
    }
    m.drive_analog(33, 300);
    m.advance(228);
    assert_eq!(m.peek(ISR, Word), Some(8));
    assert_eq!(m.peek(DATA + 12, Word), Some(VALID | INJECTED | 35));
    assert_eq!(m.peek(CEOC1, Word), Some(9));
    assert_eq!(m.peek(DATA + 4, Word), Some(0));
    m.advance(332);
    assert_eq!(m.peek(ISR, Word), Some(12));
    assert_eq!(m.peek(DATA + 16, Word), Some(VALID | INJECTED | 36));
    assert_eq!(m.peek(MSR, Word), Some(START | 33 << 9 | 4));
    m.advance(352);
    m.drive_analog(33, 900);
    m.advance(436);
    assert_eq!(m.peek(DATA + 4, Word), Some(VALID | 300));
    assert_eq!(m.peek(ISR, Word), Some(14));
    m.advance(540);
    assert_eq!(m.peek(DATA + 8, Word), Some(VALID | 34));
    assert_eq!(m.peek(CEOC1, Word), Some(31));
    assert_eq!(m.peek(ISR, Word), Some(15));
    assert_eq!(m.peek(MSR, Word), Some(0));
}

#[test]
fn repeated_injection_queues_once_and_a_normal_start_waits() {
    let mut m = board(1, 2);
    m.write(MCR, Word, JSTART, 0).unwrap();
    m.advance(40);
    m.write(MCR, Word, JSTART, 40).unwrap();
    m.write(MCR, Word, START, 40).unwrap();
    assert_eq!(m.peek(MCR, Word), Some(START | JSTART));
    m.advance(104);
    assert_eq!(m.peek(MCR, Word), Some(START));
    assert_eq!(m.peek(MSR, Word), Some(JSTART | 33 << 9 | 4));
    assert_eq!(m.read(DATA + 4, Word, 104).unwrap(), VALID | INJECTED);
    m.drive_analog(33, 620);
    m.advance(208);
    assert_eq!(m.peek(DATA + 4, Word), Some(VALID | INJECTED | 620));
    assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
    m.advance(312);
    assert_eq!(m.peek(DATA, Word), Some(VALID));
    assert_eq!(m.deadline(), u64::MAX);
}

#[test]
fn abort_one_skips_all_result_side_effects_and_abort_last_sets_only_chain_end() {
    let mut m = board(3, 0);
    m.write(MCR + 0x50, Word, 0x8020, 0).unwrap();
    m.write(MCR + 0x60, Word, 10, 0).unwrap();
    m.write(MCR + 0x40, Word, 3, 0).unwrap();
    m.write(MCR + 0x48, Word, 3, 0).unwrap();
    m.write(DMAMUX, Byte, 128 | 51, 0).unwrap();
    m.write(MCR, Word, START, 0).unwrap();
    m.advance(88);
    m.write(MCR, Word, ABORT, 88).unwrap();
    assert_eq!(m.peek(MCR, Word), Some(0));
    assert_eq!(m.peek(MSR, Word), Some(START | 33 << 9 | 4));
    m.advance(104);
    assert_eq!(m.peek(ISR, Word), Some(0));
    m.write(MCR, Word, ABORT, 104).unwrap();
    m.advance(400);
    for address in [MCR, MSR, DATA, DATA + 4, CEOC1, MCR + 0x30, HRS] {
        assert_eq!(m.peek(address, Word), Some(0), "{address:#x}");
    }
    assert_eq!(m.peek(ISR, Word), Some(1));
}

#[test]
fn aborting_both_chains_ends_scan_and_latches_jabort_until_an_injection_starts() {
    let mut m = board(3, 4);
    let scan = START | SCAN;
    m.write(MCR, Word, scan, 0).unwrap();
    m.advance(20);
    m.write(MCR, Word, scan | ABORT_CHAIN, 20).unwrap();
    assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
    assert_eq!(m.deadline(), 40);
    m.advance(40);
    m.write(MCR, Word, scan | JSTART, 40).unwrap();
    m.advance(60);
    m.write(MCR, Word, scan | ABORT_CHAIN, 60).unwrap();
    assert_eq!(m.peek(MCR, Word), Some(SCAN));
    assert_eq!(m.peek(MSR, Word), Some(JABORT));
    assert_eq!(m.peek(ISR, Word), Some(5));
    assert_eq!(m.deadline(), u64::MAX);
    m.write(MCR, Word, JSTART, 60).unwrap();
    assert_eq!(m.peek(MSR, Word), Some(JSTART | 34 << 9 | 4));
    m.advance(164);
    assert_eq!(m.peek(CEOC1, Word), Some(4));
}

#[test]
fn empty_injected_mask_finishes_without_disturbing_a_live_sample() {
    let mut m = board(1, 0);
    m.drive_analog(32, 123);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 62, Byte, 1, 0).unwrap();
    m.write(IMR, Word, 4, 0).unwrap();
    m.write(MCR, Word, START, 0).unwrap();
    m.advance(20);
    m.drive_analog(32, 700);
    m.write(MCR, Word, JSTART, 20).unwrap();
    assert_eq!(m.peek(ISR, Word), Some(4));
    assert_eq!(m.interrupt(), Some(62));
    assert_eq!(m.deadline(), 104);
    m.advance(104);
    assert_eq!(m.peek(DATA, Word), Some(VALID | 123));
    assert_eq!(m.peek(ISR, Word), Some(7));
}

#[test]
fn power_up_waits_in_adc_periods_and_a_second_power_down_cancels_it() {
    for (direct, wake, length) in [(0, 56, 104), (256, 28, 52)] {
        let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
        m.write(MCR + 0xc8, Word, 0x107, 0).unwrap();
        m.write(MASK, Word, 1, 0).unwrap();
        assert!(m.write(MCR, Word, START | direct, 0).is_err());
        m.write(MCR, Word, direct, 0).unwrap();
        m.write(MCR, Word, START, 0).unwrap();
        assert_eq!(m.peek(MSR, Word), Some(2));
        assert_eq!(m.deadline(), wake);
        m.advance(wake);
        assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
        m.advance(wake + length - 1);
        assert_eq!(m.peek(DATA, Word), Some(0));
        m.advance(wake + length);
        assert_eq!(m.peek(DATA, Word), Some(VALID));
        let now = wake + length;
        m.write(MCR, Word, 1, now).unwrap();
        m.write(MCR, Word, direct, now).unwrap();
        m.write(MCR, Word, 1, now).unwrap();
        assert_eq!(m.deadline(), u64::MAX);
        assert_eq!(m.peek(MSR, Word), Some(1));
    }
}

#[test]
fn all_eight_external_channels_use_their_own_result_and_interrupt_bits() {
    let mut m = board(1, 0);
    for id in 64..=71 {
        assert!(m.drive_analog(id, 100 + u16::from(id)));
    }
    assert!(!m.drive_analog(63, 1));
    assert!(!m.drive_analog(72, 1));
    m.write(MCR + 0xc4, Word, 3, 0).unwrap();
    m.write(MCR + 0x9c, Word, 0x204, 0).unwrap();
    m.write(MASK + 4, Word, 255, 0).unwrap();
    m.write(MCR, Word, START, 0).unwrap();
    let mut bulk = m.clone();
    m.advance(104);
    assert_eq!(m.peek(CEOC1, Word), Some(1));
    assert_eq!(m.peek(MSR, Word), Some(START | 64 << 9 | 2));
    for i in 0..8 {
        let start = 104 + i * 124;
        let address = EXTERNAL + 4 * i as u32;
        // Three system periods to select, 14 half-rate ADC periods to convert.
        assert_eq!(m.deadline(), start + 12);
        m.advance(start + 12);
        assert_eq!(m.peek(MSR, Word), Some(START | (64 + i as u32) << 9 | 4));
        m.advance(start + 123);
        assert_eq!(m.peek(address, Word), Some(0));
        m.advance(start + 124);
        assert_eq!(m.peek(address, Word), Some(VALID | (164 + i as u32)));
        assert_eq!(m.peek(CEOC2, Word), Some((2 << i) - 1));
    }
    assert_eq!(m.peek(MSR, Word), Some(0));
    bulk.advance(1096);
    for a in [CEOC1, CEOC2, MSR, ISR, DATA]
        .into_iter()
        .chain((0..8).map(|i| EXTERNAL + 4 * i))
    {
        assert_eq!(bulk.peek(a, Word), m.peek(a, Word), "{a:#x}");
    }
    m.write(CEOC2, Word, 0x81, 1096).unwrap();
    assert_eq!(m.peek(CEOC2, Word), Some(0x7e));
    assert_eq!(m.peek(CEOC1, Word), Some(1));
}

#[test]
fn injected_external_result_signals_dma_watchdog_and_channel_interrupt_independently() {
    let mut m = board(0, 0);
    m.drive_analog(71, 900);
    m.write(JMASK + 4, Word, 128, 0).unwrap();
    m.write(MCR + 0x40, Word, 3, 0).unwrap();
    m.write(MCR + 0x4c, Word, 128, 0).unwrap();
    m.write(MCR + 0x50, Word, 0x8000 | 71, 0).unwrap();
    m.write(MCR + 0x60, Word, 700 << 16, 0).unwrap();
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 62, Byte, 1, 0).unwrap();
    m.write(IMR, Word, 8, 0).unwrap();
    m.write(DMAMUX + 3, Byte, 128 | 51, 0).unwrap();
    m.write(MCR, Word, JSTART, 0).unwrap();
    m.advance(104);
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.peek(HRS, Word), Some(8));
    assert_eq!(m.peek(MCR + 0x30, Word), Some(16));
    assert_eq!(m.peek(ISR, Word), Some(12));
    m.write(MCR + 0x2c, Word, 128, 104).unwrap();
    assert_eq!(m.interrupt(), Some(62));
    m.read(DATA, Word, 104).unwrap();
    assert_eq!(m.peek(HRS, Word), Some(8));
    assert_eq!(
        m.read(EXTERNAL + 28, Word, 104).unwrap(),
        VALID | INJECTED | 900
    );
    assert_eq!(m.peek(HRS, Word), Some(0));
    assert_eq!(m.peek(CEOC2, Word), Some(128));
}

const PIT: u32 = 0xc3ff0000;
const TRIGGER: u32 = 1 << 27;
const HIGH: u32 = 1 << 26;
const LEVEL: u32 = 1 << 28;
fn start_timer(m: &mut Peripherals, index: u32, periods: u32) {
    let base = PIT + 0x100 + 16 * index;
    m.write(PIT, Word, 0, 0).unwrap();
    m.write(base, Word, periods - 1, 0).unwrap();
    // Trigger without enabling a PIT interrupt.
    m.write(base + 8, Word, 1, 0).unwrap();
}

#[test]
fn only_pit_two_is_routed_and_edges_are_one_system_period_apart() {
    for (edge, start) in [(HIGH, 40), (0, 44)] {
        let mut m = board(1, 0);
        m.drive_analog(32, 777);
        m.write(MCR, Word, TRIGGER | edge | START, 0).unwrap();
        assert_eq!(m.peek(MCR, Word), Some(TRIGGER | edge));
        start_timer(&mut m, 3, 4);
        start_timer(&mut m, 2, 10);
        m.advance(39);
        assert_eq!(m.peek(PIT + 0x13c, Word), Some(1));
        assert_eq!(m.peek(MSR, Word), Some(0));
        m.advance(40);
        assert_eq!(m.peek(PIT + 0x12c, Word), Some(1));
        assert_eq!(m.deadline(), 44);
        if edge == 0 {
            assert_eq!(m.peek(MSR, Word), Some(0));
        }
        m.advance(start);
        assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
        m.advance(start + 103);
        assert_eq!(m.peek(DATA, Word), Some(0));
        m.advance(start + 104);
        assert_eq!(m.peek(DATA, Word), Some(VALID | 777));
        assert_eq!(m.peek(MSR, Word), Some(0));
        // Subsequent expirations still trigger with TIF set. Pulses that
        // arrived during conversion did not enqueue another chain.
        m.advance(start + 120);
        assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
    }
}

#[test]
fn level_mode_needs_a_start_request_and_the_selected_signal_level() {
    let mut m = board(1, 0);
    let high = LEVEL | TRIGGER | HIGH;
    m.write(MCR, Word, high, 0).unwrap();
    start_timer(&mut m, 2, 10);
    m.advance(40);
    assert_eq!(m.peek(MSR, Word), Some(0));
    m.advance(44);
    m.write(MCR, Word, high | START, 44).unwrap();
    assert_eq!(m.peek(MSR, Word), Some(0));
    m.advance(80);
    assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
    m.advance(200);
    assert_eq!(m.peek(MSR, Word), Some(0));
    // The timer output is high at 200. Request the low level.
    m.write(MCR, Word, LEVEL | TRIGGER | START, 200).unwrap();
    assert_eq!(m.peek(MSR, Word), Some(0));
    m.advance(204);
    assert_eq!(m.peek(MSR, Word), Some(START | 32 << 9 | 4));
}

#[test]
fn an_edge_starts_a_continuous_scan_until_mode_is_cleared() {
    let mut m = board(1, 0);
    m.write(MCR, Word, TRIGGER | HIGH | SCAN, 0).unwrap();
    start_timer(&mut m, 2, 10);
    m.advance(40);
    m.write(PIT + 0x128, Word, 0, 40).unwrap();
    assert_eq!(m.peek(MCR, Word), Some(TRIGGER | HIGH | SCAN));
    m.advance(144);
    assert_eq!(m.read(DATA, Word, 144).unwrap(), VALID);
    m.drive_analog(32, 253);
    m.advance(164);
    m.write(MCR, Word, TRIGGER | HIGH, 164).unwrap();
    m.advance(248);
    assert_eq!(m.peek(DATA, Word), Some(VALID | 253));
    assert_eq!(m.peek(MSR, Word), Some(0));
    assert_eq!(m.deadline(), u64::MAX);
}

#[test]
fn pit_and_adc_phases_are_independent_of_host_step_size() {
    for edge in [0, HIGH] {
        for period in [1, 4, 10, 26, 52, 93] {
            let mut m = board(3, 0);
            m.write(MCR, Word, TRIGGER | edge | (1 << 31), 0).unwrap();
            start_timer(&mut m, 2, period);
            let mut bulk = m.clone();
            for t in 1..=1369 {
                m.advance(t);
            }
            bulk.advance(1369);
            for a in [MSR, MCR, ISR, CEOC1, DATA, DATA + 4, PIT + 0x12c] {
                assert_eq!(
                    m.peek(a, Word),
                    bulk.peek(a, Word),
                    "period {period} address {a:#x}"
                );
            }
            assert_eq!(m.deadline(), bulk.deadline(), "period {period}");
        }
    }
}

#[test]
fn a_timer_can_trigger_a_conversion_and_gate_dma_for_the_previous_result() {
    let mut m = board(1, 0);
    m.drive_analog(32, 446);
    m.write(MCR + 0x40, Word, 3, 0).unwrap();
    m.write(MCR + 0x48, Word, 1, 0).unwrap();
    m.write(DMAMUX + 2, Byte, 0xc0 | 51, 0).unwrap();
    m.write(MCR, Word, TRIGGER | HIGH, 0).unwrap();
    start_timer(&mut m, 2, 26);
    let mut bulk = m.clone();
    // 104 requests a sample, 208 coincides with the result. DMA
    // samples the old request line, then the next conversion starts.
    m.advance(104);
    m.advance(208);
    assert_eq!(m.peek(DATA, Word), Some(VALID | 446));
    assert_eq!(m.peek(HRS, Word), Some(0));
    m.advance(312);
    bulk.advance(312);
    for target in [&mut m, &mut bulk] {
        assert_eq!(target.peek(HRS, Word), Some(4));
        assert_eq!(target.read(DATA, Word, 312).unwrap(), VALID | 446);
        assert_eq!(target.peek(HRS, Word), Some(0));
    }
}
