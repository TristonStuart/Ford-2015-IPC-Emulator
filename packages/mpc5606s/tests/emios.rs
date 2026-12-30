//! Generated register stimuli only. Times below are 64 MHz reference ticks.
use e200::{Access, FaultKind, Width::*};
use mpc5606s::{Coverage, Peripherals, ResetCause};

const A: u32 = 0xc3fa0000;
const B: u32 = 0xc3fa4000;
const CGM: u32 = 0xc3fe0000;
const PCR: u32 = 0xc3f90040;
const PSMI: u32 = 0xc3f90500;
const INTC: u32 = 0xfff48000;
const RUN: u32 = 0x14000000;
const PWM: u32 = 0x0200005a;
const FORCMA: u32 = 1 << 13;
const FORCMB: u32 = 1 << 12;
const FEN: u32 = 1 << 17;
const fn ch(bank: u32, n: u32) -> u32 {
    bank + 32 * (n + 1)
}
fn write(m: &mut Peripherals, a: u32, v: u32, t: u64) {
    m.write(a, Word, v, t).unwrap();
}
fn board() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    for base in [A, B] {
        write(&mut m, base, RUN, 0);
    }
    // Both auxiliary clocks use the undivided 16 MHz internal source.
    for select in [CGM + 0x388, CGM + 0x390] {
        write(&mut m, select, 1 << 24, 0);
    }
    m
}
fn setup(m: &mut Peripherals, addr: u32, a: u32, b: u32, control: u32) {
    write(m, addr, a, 0);
    write(m, addr + 4, b, 0);
    write(m, addr + 8, 1, 0);
    write(m, addr + 12, control, 0);
}
#[test]
fn absent_channels_signal_transfer_errors_without_creating_registers() {
    let mut m = board();
    for a in [
        ch(A, 0),
        ch(A, 7),
        ch(A, 24),
        ch(B, 15),
        ch(B, 24),
        ch(B, 16) + 24,
        ch(A, 13) + 8,
    ] {
        let e = m.write(a, Word, 0, 9).err().unwrap();
        assert_eq!(
            (e.kind, e.address, e.access),
            (FaultKind::TransferError, a, Access::Write)
        );
        assert_eq!(m.peek(a, Word), None);
        assert_eq!(m.transfer_errors[&a].first_tick, 9);
    }
    assert!(m.unmodeled.is_empty());
    for a in [ch(A, 8), ch(A, 15), ch(A, 23), ch(B, 16), ch(B, 23)] {
        write(&mut m, a, 0x12345678, 10);
        assert_eq!(m.read(a, Word, 10).unwrap(), 0x5678);
    }
    // A partial access to a populated register is a separate model gap.
    assert_eq!(
        m.read(ch(A, 16), Byte, 10).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
    assert_eq!(m.unmodeled.len(), 1);
}
#[test]
fn compatibility_keeps_bus_errors_separate_across_reset() {
    let mut m = Peripherals::new(Coverage::Compatibility);
    let hole = ch(B, 5);
    write(&mut m, hole, 55, 3);
    assert_eq!(m.read(hole, Word, 4).unwrap(), 0);
    assert_eq!(m.peek(hole, Word), None);
    assert_eq!(m.transfer_errors[&hole].writes, 1);
    assert!(m.unmodeled.is_empty());
    m.reset_at(ResetCause::Software, 7);
    assert_eq!(m.transfer_errors[&hole].reads, 1);
    assert_eq!(m.transfer_errors[&hole].first_tick, 3);
    assert_eq!(m.emios_channel(1, 5, 7), None);
}
#[test]
fn duty_latches_only_at_boundary_and_edges_lag_the_comparator() {
    let mut m = board();
    let c = ch(A, 20);
    setup(&mut m, c, 2, 5, PWM);
    assert_eq!(m.deadline(), 8);
    write(&mut m, c, 3, 4);
    write(&mut m, c + 4, 7, 4);
    let view = m.emios_channel(0, 20, 4).unwrap();
    assert_eq!(
        (view.a, view.b, view.pending_a, view.pending_b),
        (2, 5, 3, 7)
    );
    m.advance(8);
    assert_eq!(m.peek_at(c + 8, Word, 8), Some(3));
    assert_eq!(m.peek(c + 16, Word), Some(0));
    assert_eq!(m.deadline(), 12);
    m.advance(12);
    assert_eq!(m.peek(c + 16, Word), Some(1));
    write(&mut m, c + 16, 1, 12);
    m.advance(19);
    assert_eq!(m.read(c, Word, 19).unwrap(), 2);
    m.advance(20);
    let view = m.emios_channel(0, 20, 20).unwrap();
    assert_eq!((view.counter, view.a, view.b, view.periods), (1, 3, 7, 1));
    assert!(!view.high);
    m.advance(24);
    assert!(m.emios_channel(0, 20, 24).unwrap().high);
    m.advance(35);
    assert!(m.emios_channel(0, 20, 35).unwrap().high);
    m.advance(36);
    assert!(!m.emios_channel(0, 20, 36).unwrap().high);
}
#[test]
fn update_disable_freezes_comparators_without_stopping_counter() {
    let mut m = board();
    let c = ch(A, 16);
    setup(&mut m, c, 2, 5, PWM);
    write(&mut m, A + 8, 1 << 16, 1);
    write(&mut m, c, 4, 2);
    write(&mut m, c + 4, 9, 3);
    m.advance(40);
    let s = m.emios_channel(0, 16, 40).unwrap();
    assert_eq!((s.a, s.b, s.periods), (2, 5, 2));
    write(&mut m, A + 8, 0, 41);
    assert_eq!(m.read(c + 4, Word, 41).unwrap(), 5);
    m.advance(60);
    let s = m.emios_channel(0, 16, 60).unwrap();
    assert_eq!((s.a, s.b, s.periods), (4, 9, 3));
}
#[test]
fn timer_clocks_are_independent_and_stopped_channels_keep_their_count() {
    let mut m = board();
    write(&mut m, A, RUN | (1 << 8), 0);
    write(&mut m, CGM + 0x394, 0x81000000, 0);
    setup(&mut m, ch(A, 18), 7, 10, PWM | 2 << 26);
    setup(&mut m, ch(B, 18), 7, 10, PWM);
    m.advance(48);
    assert_eq!(m.emios_channel(0, 18, 48).unwrap().counter, 3);
    assert_eq!(m.emios_channel(1, 18, 48).unwrap().counter, 7);
    write(&mut m, A + 12, 1 << 18, 48);
    write(&mut m, CGM + 0x394, 0, 48);
    m.advance(480);
    assert_eq!(m.peek_at(ch(A, 18) + 8, Word, 480), Some(3));
    assert_eq!(m.peek_at(ch(B, 18) + 8, Word, 480), Some(7));
    write(&mut m, A + 12, 0, 480);
    m.advance(504);
    assert_eq!(m.peek_at(ch(A, 18) + 8, Word, 504), Some(4));
    assert_eq!(m.peek_at(ch(B, 18) + 8, Word, 504), Some(7));
}
#[test]
fn forced_matches_are_strobes_and_do_not_raise_a_flag() {
    let mut m = board();
    let c = ch(B, 16);
    setup(&mut m, c, 3, 8, PWM);
    write(&mut m, c + 12, PWM | FORCMB, 4);
    assert_eq!(m.peek(c + 12, Word), Some(PWM));
    assert_eq!(m.peek(c + 8, Word), Some(1));
    assert_eq!(m.peek(c + 16, Word), Some(2));
    write(&mut m, c + 12, PWM | FORCMA, 8);
    assert_eq!(m.peek(c + 16, Word), Some(0));
    assert_eq!(m.peek(B + 4, Word), Some(0));
    assert_eq!(m.emios_channel(1, 16, 8).unwrap().periods, 0);
}
#[test]
fn both_polarities_cover_zero_and_full_duty_cycles() {
    for (a, polarity, high) in [
        (0, 0, false),
        (5, 0, true),
        (7, 0, true),
        (0, 128, true),
        (5, 128, false),
    ] {
        let mut m = board();
        setup(&mut m, ch(B, 19), a, 5, PWM | polarity);
        m.advance(64);
        let x = m.emios_channel(1, 19, 64).unwrap();
        assert_eq!(x.periods, 3);
        assert_eq!(x.high, high);
        let before = x.edges;
        m.advance(100);
        assert_eq!(m.emios_channel(1, 19, 100).unwrap().edges, before);
    }
}
#[test]
fn shared_irq_stays_asserted_until_the_last_flag_is_cleared() {
    let mut m = board();
    write(&mut m, INTC, 1, 0);
    write(&mut m, INTC + 8, 0, 0);
    m.write(INTC + 64 + 158, Byte, 4, 0).unwrap();
    for n in [18, 19] {
        setup(&mut m, ch(B, n), 2, 5, PWM | FEN);
    }
    m.advance(24);
    assert_eq!(m.interrupt(), Some(158));
    assert_eq!(m.peek(B + 4, Word), Some(3 << 18));
    assert_eq!(m.peek(ch(B, 18) + 16, Word), Some(0x80000003));
    write(&mut m, ch(B, 18) + 16, 1, 24);
    assert_eq!(m.peek(ch(B, 18) + 16, Word), Some(2));
    write(&mut m, INTC + 24, 0, 24);
    assert_eq!(m.interrupt(), Some(158));
    write(&mut m, ch(B, 19) + 16, 1, 24);
    write(&mut m, INTC + 24, 0, 24);
    assert_eq!(m.interrupt(), None);
}
#[test]
fn input_mux_output_mux_and_latches_are_separate() {
    let mut m = board();
    let c = ch(A, 20);
    write(&mut m, c + 12, 0x80, 0);
    m.write(PCR + 2 * 119, Half, 0x100, 0).unwrap();
    m.drive_pin(119, true);
    assert_eq!(m.peek(c + 16, Word), Some(0));
    m.write(PSMI + 27, Byte, 1, 0).unwrap();
    assert_eq!(m.peek(c + 16, Word), Some(5));
    write(&mut m, c + 12, 0x81, 0);
    assert!(!m.output_pin(119));
    m.write(PCR + 2 * 119, Half, 0x900, 0).unwrap();
    assert_eq!(m.emios_pin(119), Some((0, 20, true)));
    assert!(m.output_pin(119));
    m.write(PCR + 2 * 119, Half, 0x200, 0).unwrap();
    assert!(!m.output_pin(119));
    assert_eq!(m.emios_pin(119), None);
}
#[test]
fn unavailable_modes_and_invalid_periods_do_not_start_counters() {
    let mut m = board();
    for (c, v) in [
        (ch(A, 9), PWM),
        (ch(B, 20), PWM),
        (ch(B, 16), 0x60),
        (ch(B, 17), 0x40000001), // unmodeled output disable feedback
    ] {
        assert_eq!(
            m.write(c + 12, Word, v, 0).err().unwrap().kind,
            FaultKind::UnsupportedRegister
        );
        assert_eq!(m.peek(c + 12, Word), Some(0));
    }
    assert_eq!(m.deadline(), u64::MAX);
    // A DMA-selected GPIO output is legal. No FEN, no request.
    write(&mut m, ch(B, 17) + 12, 0x01000001, 0);
    assert_eq!(m.peek(ch(B, 17) + 12, Word), Some(0x01000001));
    assert_eq!(m.deadline(), u64::MAX);
}

#[test]
fn prescaler_preserves_a_fractional_rate_at_exact_division_boundaries() {
    let mut m = board();
    // 16 MHz FIRC divided by 3. Rounding to 5333333 Hz loses an edge at tick 12.
    write(&mut m, CGM + 0x38c, 0x82000000, 0);
    setup(&mut m, ch(A, 17), 3, 11, PWM);
    for now in [1, 11, 12, 13, 128, 132, 750, 1025, 64000, 160000] {
        m.advance(now);
        let sample = m.emios_channel(0, 17, now).unwrap();
        let edges = now / 12;
        assert_eq!(sample.periods, edges / 11);
        assert_eq!(u64::from(sample.counter), 1 + edges % 11);
    }
}

#[test]
fn counter_past_the_period_wraps_before_resuming_normal_matches() {
    let mut m = board();
    let c = ch(A, 19);
    write(&mut m, c, 2, 0);
    write(&mut m, c + 4, 5, 0);
    write(&mut m, c + 8, 65534, 0);
    write(&mut m, c + 12, PWM, 0);
    m.advance(8);
    assert_eq!(m.peek_at(c + 8, Word, 8), Some(1));
    assert_eq!(m.peek(c + 16, Word), Some(0x8000));
    write(&mut m, c + 16, 0x8000, 8);
    m.advance(28);
    assert_eq!(m.emios_channel(0, 19, 28).unwrap().periods, 1);
    assert_eq!(m.peek(c + 16, Word), Some(1));
}

#[test]
fn counter_steady_state_matches_a_direct_tick_by_tick_waveform() {
    // Use only the ratio and absolute elapsed time in the reference
    // calculation. The device under test advances by comparator deadlines.
    for (a, b, div, invert) in [
        (0, 7, 1, false),
        (1, 2, 1, true),
        (2, 5, 2, false),
        (4, 7, 3, true),
        (9, 9, 4, false),
    ] {
        let mut m = board();
        let control = PWM | ((div - 1) << 26) | if invert { 128 } else { 0 };
        setup(&mut m, ch(A, 17), a, b, control);
        let interval = 4 * u64::from(div);
        let period = u64::from(b) * interval;
        for time in 0..(4 * period + 9) {
            m.advance(time);
            let sample = m.emios_channel(0, 17, time).unwrap();
            let t = time.saturating_sub(4);
            let on = t >= period && (t % period) < u64::from(a) * interval;
            assert_eq!(sample.high, invert ^ on, "at tick {time}");
            assert_eq!(u64::from(sample.counter), (time % period) / interval + 1);
        }
    }
}

#[test]
fn controller_reset_cancels_pending_activity() {
    let mut m = board();
    let c = ch(B, 21);
    setup(&mut m, c, 2, 3, PWM);
    m.advance(8);
    assert_eq!(m.deadline(), 12);
    m.reset_at(ResetCause::Software, 10);
    assert_eq!(m.deadline(), u64::MAX);
    m.advance(100);
    assert_eq!(m.peek_at(c + 16, Word, 100), Some(0));
    assert_eq!(m.emios_channel(1, 21, 100).unwrap().periods, 0);
}

#[test]
fn optional_missing_slot_experiment_never_adds_general_storage_or_swallows_reads() {
    let mut m = Peripherals::new(Coverage::AssumeUnusedWrites);
    for (address, width) in [
        (ch(A, 0), Word),
        (ch(B, 15), Word),
        (ch(A, 28) + 12, Word),
        (0xffe44042, Half),
    ] {
        m.write(address, width, 0x55, 9).unwrap();
        assert_eq!(m.assumed_writes[&address].writes, 1);
        assert!(m.read(address, width, 19).is_err());
    }
    assert!(m.write(ch(A, 0) + 24, Word, 0, 20).is_err());
    assert!(m.write(ch(B, 9), Byte, 0, 21).is_err());
    assert!(m.write(0xc3fff000, Word, 0, 22).is_err());
    assert!(m.write(ch(B, 16) + 12, Word, 0x60, 23).is_err());
    assert_eq!(m.assumed_writes.len(), 4);
    m.reset_at(ResetCause::Host, 50);
    assert_eq!(m.assumed_writes.len(), 4);
    assert_eq!(m.peek(0xffe44042, Half), Some(0));
    assert_eq!(m.peek(ch(A, 0), Word), None);
}

#[test]
fn zero_in_stopped_shadow_register_is_not_an_invalid_active_period() {
    let mut m = board();
    let a = ch(A, 18);
    setup(&mut m, a, 3, 20, PWM);
    write(&mut m, A, 0, 8);
    write(&mut m, a, 0, 10);
    write(&mut m, a + 4, 0, 12);
    let staged = m.emios_channel(0, 18, 15).unwrap();
    assert_eq!(
        (staged.a, staged.b, staged.pending_a, staged.pending_b),
        (3, 20, 0, 0)
    );
    assert_eq!(staged.source_hz, 0);
    write(&mut m, a + 8, 0, 16);
    write(&mut m, a + 12, 0, 18);
    m.advance(200000);
    assert_eq!(m.invalid_pwm_reloads(), 0);
    assert!(m.unmodeled.is_empty());
    assert_eq!(m.deadline(), u64::MAX)
}

#[test]
fn active_invalid_period_is_reported_only_at_the_boundary_and_never_spins() {
    let mut m = board();
    let c = ch(A, 16);
    setup(&mut m, c, 2, 4, PWM);
    write(&mut m, c + 4, 0, 1);
    m.advance(15);
    assert_eq!(m.invalid_pwm_reloads(), 0);
    m.advance(16);
    assert_eq!(m.invalid_pwm_reloads(), 1);
    assert_eq!(m.emios_channel(0, 16, 16).unwrap().source_hz, 0);
    m.advance(1_000_000);
    assert_eq!(m.invalid_pwm_reloads(), 1);
    assert_eq!(m.deadline(), u64::MAX);
}

#[test]
fn both_timer_banks_route_flag_dma_and_acknowledge_only_hardware_service() {
    use mpc5606s::Beat;
    const DMA: u32 = 0xfff44000;
    const MUX: u32 = 0xfffdc000;
    const TCD: u32 = DMA + 0x1000;
    for (bank, n, source) in [
        (A, 16, 23),
        (A, 23, 30),
        (B, 16, 31),
        (B, 18, 33),
        (B, 23, 38),
    ] {
        let mut m = board();
        write(&mut m, INTC, 1, 0);
        write(&mut m, INTC + 8, 0, 0);
        for vector in 141..=160 {
            m.write(INTC + 64 + vector, Byte, 6, 0).unwrap();
        }
        for (i, v) in [0x100, 1, 1, 0, 0x200, 0x10001, 0, 0x10008]
            .into_iter()
            .enumerate()
        {
            write(&mut m, TCD + 4 * i as u32, v, 0);
        }
        let channel = ch(bank, n);
        setup(&mut m, channel, 2, 48, PWM | FEN | 1 << 24);
        m.write(MUX, Byte, 0x80 | source, 0).unwrap();
        m.advance(20);
        assert_eq!(m.interrupt(), None);
        assert_eq!(m.peek(bank + 4, Word), Some(1 << n));
        assert_eq!(m.peek(DMA + 52, Word), Some(1));
        assert!(m.poll_dma(20).is_none());
        m.write(DMA + 24, Byte, 0, 20).unwrap();
        m.advance(28);
        assert_eq!(m.poll_dma(28), None);
        assert_eq!(m.peek(bank + 4, Word), Some(0));
        assert_eq!(m.peek(DMA + 52, Word), Some(0));
        assert_eq!(
            m.poll_dma(44),
            Some(Beat::Read {
                address: 0x100,
                width: Byte
            })
        );
        m.complete_dma(Ok(0x55)).unwrap();
        assert_eq!(
            m.poll_dma(48),
            Some(Beat::Write {
                address: 0x200,
                width: Byte,
                value: 0x55
            })
        );
        m.complete_dma(Ok(0)).unwrap();
        m.poll_dma(64);
        assert_eq!(m.dma_count, 1);
        m.advance(205);
        assert_eq!(m.peek(DMA + 52, Word), Some(1));
        assert_eq!(m.peek(DMA + 12, Word), Some(0));
        m.write(channel + 16, Word, 1, 205).unwrap();
        assert_eq!(m.peek(DMA + 52, Word), Some(0));
    }
}
#[test]
fn changing_a_pending_pwm_flag_between_irq_and_dma_does_not_hide_the_sibling() {
    const MUX: u32 = 0xfffdc000;
    const HRS: u32 = 0xfff44034;
    let mut m = board();
    write(&mut m, INTC, 1, 0);
    write(&mut m, INTC + 8, 0, 0);
    m.write(INTC + 64 + 158, Byte, 4, 0).unwrap();
    m.write(MUX + 2, Byte, 0x80 | 33, 0).unwrap();
    setup(&mut m, ch(B, 18), 2, 48, PWM | FEN | 1 << 24);
    setup(&mut m, ch(B, 19), 2, 48, PWM | FEN);
    m.advance(20);
    assert_eq!(m.interrupt(), Some(158));
    assert_eq!(m.peek(HRS, Word), Some(4));
    write(&mut m, ch(B, 19) + 16, 1, 20);
    write(&mut m, INTC + 24, 0, 20);
    assert_eq!(m.interrupt(), None);
    write(&mut m, ch(B, 18) + 12, PWM | FEN, 20);
    assert_eq!(m.interrupt(), Some(158));
    assert_eq!(m.peek(HRS, Word), Some(0));
}
