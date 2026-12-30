use e200::Width::*;
use mpc5606s::{ClockConfig, ClockPhase::*, Coverage, Peripherals, ResetCause};
use std::num::NonZeroU32;

const CGM: u32 = 0xc3fe0000;
const PLL: u32 = CGM + 0xa0;
const ME: u32 = 0xc3fdc000;
const RGM: u32 = 0xc3fe4000;
const PIT: u32 = 0xc3ff0100;
fn request(m: &mut Peripherals, mode: u32, now: u64) {
    for control in [0x5af0, 0xa50f] {
        m.write(ME + 4, Word, mode << 28 | control, now).unwrap();
    }
}
fn configure(m: &mut Peripherals, ramp: bool) {
    m.write(CGM, Word, 0x00010000, 0).unwrap();
    m.write(PLL, Word, 0x01400000 | u32::from(ramp) << 8, 0)
        .unwrap();
    m.write(ME + 0x30, Word, 0x001f00f4, 0).unwrap();
    request(m, 4, 0);
}

#[test]
fn timed_run_transition_latches_the_request_and_progressively_changes_sysclk() {
    let mut m = Peripherals::new(Coverage::Strict);
    assert_eq!(m.system_hz(), 16_000_000);
    assert_eq!(m.ticks_for_cpu(4), 16);
    assert_eq!(m.peek(ME, Word), Some(0x301f0010));
    configure(&mut m, true);
    assert_eq!(m.clock_phase(), Crystal);
    assert_eq!(m.deadline(), 8192);
    // The following write applies on the next request.
    m.write(ME + 0x30, Word, 0x001f0010, 1).unwrap();
    m.advance(8191);
    assert_eq!(m.read(CGM, Word, 8191).unwrap() & 128, 0);
    assert_eq!(m.read(ME, Word, 8191).unwrap() >> 27, 7);
    m.advance(8192);
    assert_eq!(m.clock_phase(), Lock);
    assert_ne!(m.read(CGM, Word, 8192).unwrap() & 128, 0);
    assert_eq!(m.deadline(), 20992);
    m.advance(20991);
    assert_eq!(m.peek(PLL, Byte), Some(1));
    assert_eq!(m.peek(PLL + 3, Byte), Some(0));
    m.advance(20992);
    assert_eq!(m.clock_phase(), Switch);
    for a in [PLL, PLL + 32] {
        assert_eq!(m.peek(a + 3, Byte), Some(24));
        m.write(a + 3, Byte, 16, 20992).unwrap();
        assert_eq!(m.peek(a + 3, Byte), Some(8));
    }
    for (at, phase, mhz) in [
        (20993, DivideBy8, 8),
        (21001, DivideBy4, 16),
        (21017, DivideBy2, 32),
        (21049, Stable, 64),
    ] {
        assert_eq!(m.deadline(), at);
        m.advance(at);
        assert_eq!(m.clock_phase(), phase);
        assert_eq!(m.system_hz(), mhz * 1_000_000);
    }
    assert_eq!(m.ticks_for_cpu(4), 4);
    assert_eq!(m.peek(ME, Word), Some(0x401f00f4));
    assert_eq!(m.peek(ME + 12, Word), Some(1));
    m.write(ME + 15, Byte, 1, 21049).unwrap();
    assert_eq!(m.peek(ME + 12, Word), Some(0));
    request(&mut m, 4, 21050);
    m.advance(21051);
    assert_eq!(m.system_hz(), 16_000_000);
    assert_eq!(m.peek(PLL + 3, Byte), Some(16));
    assert_eq!(m.mode_transitions(), 2);
}

#[test]
fn missing_crystal_and_invalid_dividers_never_manufacture_a_lock() {
    for crystal_hz in [None, NonZeroU32::new(4_000_000)] {
        let mut m = Peripherals::with_clocks(
            Coverage::Strict,
            ClockConfig {
                crystal_hz,
                ..ClockConfig::default()
            },
        );
        if crystal_hz.is_some() {
            m.write(PLL + 32, Word, 0, 0).unwrap();
        }
        configure(&mut m, false);
        m.advance(64_000_000);
        assert_eq!(m.clock_phase(), WaitingForSource);
        assert_eq!(m.peek(PLL + 3, Byte), Some(0));
        assert_eq!(m.peek(ME + 12, Word), Some(0));
        assert_eq!(m.system_hz(), 16_000_000);
        assert_eq!(m.mode_transitions(), 0);
    }
}

#[test]
fn live_pit_tracks_system_clock_across_a_switch() {
    let mut m = Peripherals::from_drun(
        Coverage::Strict,
        ClockConfig {
            lock_us: 0,
            ..ClockConfig::default()
        },
        0x18,
    );
    m.write(0xc3ff0000, Word, 0, 0).unwrap();
    m.write(PIT, Word, 9999, 0).unwrap();
    m.write(PIT + 8, Word, 1, 0).unwrap();
    assert_eq!(m.deadline(), 40000);
    configure(&mut m, false);
    m.advance(8193);
    assert_eq!(m.system_hz(), 64_000_000);
    // 2,048 cycles at 16 MHz followed by 7,952 cycles at 64 MHz.
    assert_eq!(m.deadline(), 16145);
    m.advance(16144);
    assert_eq!(m.peek(PIT + 12, Word), Some(0));
    m.advance(16145);
    assert_eq!(m.peek(PIT + 12, Word), Some(1));
    assert_eq!(m.deadline(), 26145);
}

#[test]
fn invalid_or_incomplete_mode_requests_leave_the_board_running() {
    let mut m = Peripherals::new(Coverage::Strict);
    for value in [0xa50f, 0x40005af0, 0xa50f] {
        m.write(ME + 4, Word, value, 0).unwrap();
    }
    assert_eq!(m.reset_requested, None);
    request(&mut m, 5, 0);
    assert_eq!(m.peek(ME + 12, Word), Some(4));
    assert_eq!(m.peek(ME + 20, Word), Some(4));
    m.write(ME + 12, Word, 4, 0).unwrap();
    m.write(ME + 0x30, Word, 0x001f0014, 0).unwrap();
    request(&mut m, 4, 0);
    assert_eq!(m.peek(ME + 12, Word), Some(8));
    assert_eq!(m.clock_phase(), Stable);
    assert_eq!(m.mode_transitions(), 0);
    request(&mut m, 0, 1);
    assert_eq!(m.reset_requested, Some(ResetCause::Software));
}

#[test]
fn reset_preserves_sticky_causes_and_clock_profile_but_cancels_pending_events() {
    let profile = ClockConfig {
        crystal_hz: NonZeroU32::new(8_000_000),
        lock_us: 41,
    };
    let mut m = Peripherals::with_clocks(Coverage::Strict, profile);
    assert_eq!(m.peek(RGM, Word), Some(0x8000));
    configure(&mut m, false);
    assert_eq!(m.deadline(), 4096);
    m.reset_at(ResetCause::Software, 4095);
    assert_eq!(m.clock_phase(), Stable);
    assert_eq!(m.peek(RGM, Word), Some(0x48000));
    assert_eq!(m.clock_profile(), profile);
    m.advance(65536);
    assert_eq!(m.mode_transitions(), 0);
    m.write(RGM + 2, Half, 0x8000, 65536).unwrap();
    assert_eq!(m.peek(RGM, Word), Some(0x40000));
    m.reset_at(ResetCause::WatchdogExpired, 65537);
    assert_eq!(m.peek(RGM, Word), Some(4));
}

#[test]
fn divider_and_peripheral_configuration_respect_big_endian_byte_lanes() {
    let mut m = Peripherals::new(Coverage::Strict);
    m.write(CGM + 0x37d, Byte, 0x83, 0).unwrap();
    assert_eq!(m.peek(CGM + 0x37c, Word), Some(0x80838000));
    m.write(CGM + 0x37d, Byte, 0, 0).unwrap();
    assert_eq!(m.peek(CGM + 0x37c, Word), Some(0x80038000));
    m.write(ME + 0xc4, Byte, 1, 0).unwrap();
    m.write(ME + 0x84, Word, 1 << 4, 0).unwrap();
    assert_eq!(m.peek(ME + 0x60, Word), Some(0));
    request(&mut m, 4, 0);
    m.advance(1);
    assert_eq!(m.peek(ME + 0x60, Word), Some(16));
}

#[test]
fn masked_clock_events_can_be_enabled_and_cleared_after_the_fact() {
    let mut m = Peripherals::new(Coverage::Strict);
    let intc = 0xfff48000;
    m.write(intc, Word, 1, 0).unwrap();
    m.write(intc + 8, Word, 0, 0).unwrap();
    for n in [52, 57] {
        m.write(intc + 64 + n, Byte, 5, 0).unwrap();
    }
    configure(&mut m, false);
    m.advance(8192);
    assert_eq!(m.interrupt(), None);
    m.write(CGM + 2, Byte, 0x80, 8192).unwrap();
    assert_eq!(m.interrupt(), Some(57));
    m.write(CGM + 3, Byte, 0x80, 8192).unwrap();
    m.write(intc + 24, Word, 0, 8192).unwrap();
    m.advance(20993);
    assert_eq!(m.interrupt(), None);
    m.write(ME + 16, Word, 1, 20993).unwrap();
    assert_eq!(m.interrupt(), Some(52));
    m.write(ME + 12, Word, 1, 20993).unwrap();
    m.write(intc + 24, Word, 0, 20993).unwrap();
    assert_eq!(m.interrupt(), None);
}

#[test]
fn fractional_ticks_do_not_drift_between_instructions() {
    let mut m = Peripherals::with_clocks(
        Coverage::Strict,
        ClockConfig {
            crystal_hz: NonZeroU32::new(12_000_000),
            lock_us: 0,
        },
    );
    m.write(CGM, Word, 0x10000, 0).unwrap();
    m.write(ME + 0x30, Word, 0x001f0033, 0).unwrap();
    request(&mut m, 4, 0);
    m.advance(4096);
    assert_eq!(m.system_hz(), 12_000_000);
    assert_eq!((0..3000).map(|_| m.ticks_for_cpu(4)).sum::<u64>(), 64000);
}
