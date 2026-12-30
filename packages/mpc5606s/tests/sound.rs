//! The device output is the digital line before any external speaker filter.
use e200::Width::*;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const A16: u32 = 0xc3fa0220;
const B16: u32 = 0xc3fa4220;
const SGL: u32 = 0xffe78000;
const INTC: u32 = 0xfff48000;
const MIX: u32 = 1 << 31;
const COUNTER: u32 = 1 << 30;
const RUN: u32 = 1 << 29;
const PERIODIC: u32 = 1 << 28;
const IRQ: u32 = 1 << 27;
fn put(m: &mut Peripherals, a: u32, v: u32, time: u64) {
    m.write(a, Word, v, time).unwrap();
}
fn high_source() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    put(&mut m, A16 + 12, 0x81, 0);
    m
}
#[test]
fn mixer_selects_across_banks_and_tracks_muxed_output_pad() {
    let mut m = high_source();
    let control = MIX | RUN | (8 << 16);
    put(&mut m, SGL, control, 0);
    m.advance(4);
    assert!(!m.sound_signal(4).high);
    put(&mut m, B16 + 12, 0x81, 4);
    assert!(m.sound_signal(4).high);
    assert_eq!(m.sound_pin(40), None);
    m.write(0xc3f90090, Half, 0x800, 4).unwrap();
    assert!(m.output_pin(40));
    assert_eq!(m.sound_pin(40), Some(true));
    m.advance(14);
    put(&mut m, B16 + 12, 1, 14);
    assert!(!m.output_pin(40));
    assert_eq!(m.sound_signal(14).high_ticks, 10);
    // With mixing disabled the output follows mux A alone.
    put(&mut m, SGL, RUN, 14);
    assert!(m.output_pin(40));
    put(&mut m, SGL, 0, 16);
    assert!(!m.output_pin(40));
    assert_eq!(m.sound_signal(16).high_ticks, 12);
}
#[test]
fn duration_finish_latches_before_enabling_irq_and_clears_on_one() {
    let mut m = high_source();
    put(&mut m, INTC, 1, 0);
    put(&mut m, INTC + 8, 0, 0);
    m.write(INTC + 64 + 183, Byte, 4, 0).unwrap();
    put(&mut m, SGL + 4, 3, 0);
    assert_eq!(m.read(SGL + 4, Word, 0).unwrap(), 0);
    let mode = COUNTER | (1 << 9);
    put(&mut m, SGL, mode, 0);
    assert_eq!(m.deadline(), 4);
    m.advance(3);
    assert!(!m.sound_signal(3).running);
    m.advance(4);
    // Three reload counts at system / 64 / 2, at 16 MHz.
    let end = 4 + 3 * 64 * 2 * 4;
    assert_eq!(m.deadline(), end);
    m.advance(end - 1);
    assert!(m.sound_signal(end - 1).high);
    m.advance(end);
    assert_eq!(m.sound_signal(end).high_ticks, end - 4);
    assert_eq!(m.peek(SGL + 16, Word), Some(1));
    assert_eq!(m.interrupt(), None);
    put(&mut m, SGL, mode | IRQ, end);
    assert_eq!(m.interrupt(), Some(183));
    assert_eq!(m.deadline(), u64::MAX);
    put(&mut m, SGL + 16, 0, end);
    assert_eq!(m.peek(SGL + 16, Word), Some(1));
    put(&mut m, SGL + 16, 1, end);
    put(&mut m, INTC + 24, 0, end);
    assert_eq!(m.interrupt(), None);
}
#[test]
fn periodic_mode_reloads_high_and_low_independently_until_duration_expires() {
    let mut m = high_source();
    for (off, n) in [(4, 5), (8, 1), (12, 2)] {
        put(&mut m, SGL + off, n, 0);
    }
    put(&mut m, SGL, COUNTER | PERIODIC, 0);
    for (i, active) in [true, false, false, true, false, false]
        .into_iter()
        .enumerate()
    {
        let now = 4 + i as u64 * 256;
        m.advance(now);
        assert_eq!(m.sound_signal(now).high, active);
    }
    let signal = m.sound_signal(1284);
    assert_eq!(
        (signal.completions, signal.edges, signal.high_ticks),
        (1, 4, 512)
    );
    assert!(!signal.running);
    m.reset_at(ResetCause::Host, 1300);
    assert_eq!(m.sound_signal(1300), Default::default());
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn same_control_writes_do_not_restart_a_running_period_or_its_duration() {
    let mut m = high_source();
    put(&mut m, SGL + 4, 1, 0);
    put(&mut m, SGL + 8, 1, 0);
    put(&mut m, SGL + 12, 1, 0);
    let mode = RUN | PERIODIC | COUNTER;
    put(&mut m, SGL, mode, 0);
    m.advance(120);
    put(&mut m, SGL, mode, 120);
    m.advance(260);
    assert!(!m.sound_signal(260).high);
    m.advance(516);
    assert!(m.sound_signal(516).high);
    assert_eq!(m.sound_signal(516).completions, 0);
    put(&mut m, SGL, 0, 516);
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn coincident_opposite_edges_do_not_create_a_false_mixer_pulse() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    for (bank, select, polarity) in [(A16, 0xc3fe0388, 0), (B16, 0xc3fe0390, 128)] {
        put(&mut m, select, 1 << 24, 0);
        put(&mut m, bank - 0x220, 0x14000000, 0);
        put(&mut m, bank, 1, 0);
        put(&mut m, bank + 4, 3, 0);
        put(&mut m, bank + 8, 1, 0);
        put(&mut m, bank + 12, 0x0200005a | polarity, 0);
    }
    put(&mut m, SGL, MIX | RUN | (8 << 16), 0);
    m.advance(1024);
    assert!(m.emios_channel(0, 16, 1024).unwrap().edges > 100);
    assert_eq!(m.sound_signal(1024).edges, 0);
    assert_eq!(m.sound_signal(1024).high_ticks, 0);
}
