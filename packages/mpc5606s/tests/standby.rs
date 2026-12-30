//! STANDBY behaves differently from a register fallback or an idle loop.
use e200::Width::{Byte, Word};
use mpc5606s::{ClockPhase, Coverage, Peripherals, ResetCause};
const ME: u32 = 0xc3fdc000;
const WAKE: u32 = 0xc3f94000;
const RTC: u32 = 0xc3fec000;
const RGM: u32 = 0xc3fe4000;
fn board() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(ME + 8, Word, 0x201f, 0).unwrap();
    m.write(ME + 0x54, Word, 0x0085000f, 0).unwrap();
    m
}
fn suspend(m: &mut Peripherals, at: u64) {
    m.write(ME + 4, Word, 0xd0005af0, at).unwrap();
    m.write(ME + 4, Word, 0xd000a50f, at).unwrap();
}

#[test]
fn a_disabled_request_or_a_missing_second_key_does_not_stop_the_core() {
    let mut m = Peripherals::new(Coverage::Strict);
    suspend(&mut m, 0);
    m.advance(10);
    assert_eq!(m.peek(ME + 0x14, Word), Some(4));
    assert_eq!(m.system_hz(), 16_000_000);
    m.write(ME + 8, Word, 0x201f, 10).unwrap();
    m.write(ME + 4, Word, 0xd0005af0, 10).unwrap();
    m.advance(20);
    assert!(!m.in_standby());
    m.write(ME + 4, Word, 0xc000a50f, 20).unwrap();
    m.advance(30);
    assert_eq!(m.mode_transitions(), 0);
}

#[test]
fn active_wake_blocks_entry_including_the_last_clock_boundary() {
    let mut m = board();
    m.write(WAKE + 0x28, Word, 1, 0).unwrap();
    m.write(WAKE + 0x1c, Word, 1, 0).unwrap();
    m.drive_pin(0, true);
    suspend(&mut m, 0);
    assert_eq!(m.clock_phase(), ClockPhase::Stable);
    m.drive_pin(0, false);
    m.write(WAKE + 0x14, Word, 1, 2).unwrap();
    suspend(&mut m, 2);
    assert_eq!(m.clock_phase(), ClockPhase::Suspending);
    m.drive_pin(0, true);
    m.advance(3);
    assert_eq!(m.clock_phase(), ClockPhase::Stable);
    assert_eq!(m.peek(ME, Word), Some(0x301f0010));
    m.write(WAKE + 0x14, Word, 1, 4).unwrap();
    suspend(&mut m, 4);
    m.advance(5);
    assert_eq!(m.peek(ME, Word), Some(0xd085000f));
    assert_eq!(m.peek(ME + 12, Word), Some(0));
    assert_eq!(m.clock_phase(), ClockPhase::Standby);
    assert_eq!(m.mode_transitions(), 1);
    assert_eq!(m.system_hz(), 0);
    assert_eq!(m.deadline(), u64::MAX);
    m.advance(1 << 38);
    assert!(m.reset_requested.is_none());
    m.drive_pin(0, false);
    m.advance((1 << 38) + 1);
    assert!(m.reset_requested.is_none());
    m.drive_pin(0, true);
    m.advance((1 << 38) + 2);
    assert_eq!(m.reset_requested, Some(ResetCause::StandbyWake));
    let original = m.peek(RGM, Word);
    m.reset_at(ResetCause::StandbyWake, (1 << 38) + 2);
    assert_eq!(m.peek(RGM, Word), original);
    assert_eq!(m.system_hz(), 16_000_000);
    assert_eq!(m.peek(WAKE + 0x14, Word), Some(1));
    m.write(WAKE + 0x14, Word, 1, (1 << 38) + 3).unwrap();
    m.drive_pin(0, true);
    assert!(!m.wakeup_requested());
}
#[test]
fn api_is_clocked_by_its_low_power_policy_and_cleared_only_at_the_source() {
    for enabled in [false, true] {
        let mut m = board();
        // SIRC 128 kHz, 7 periods at first API match, no interrupt enable.
        m.write(RTC + 4, Word, 0x80009004, 0).unwrap();
        m.write(ME + 0xa8, Word, 0x2000, 0).unwrap();
        if enabled {
            m.write(ME + 0xc0 + 91, Byte, 2 << 3, 0).unwrap();
        }
        suspend(&mut m, 0);
        m.advance(1);
        if !enabled {
            assert_eq!(m.deadline(), u64::MAX);
            m.advance(3500);
            assert!(m.reset_requested.is_none());
            continue;
        }
        assert_eq!(m.deadline(), 3500);
        m.advance(3499);
        assert_eq!(m.wake_flags(), 0);
        m.advance(3500);
        assert_eq!(m.wake_flags(), 1 << 19);
        assert_eq!(m.reset_requested, Some(ResetCause::StandbyWake));
        m.reset_at(ResetCause::StandbyWake, 3500);
        assert_eq!(m.peek_at(RTC + 12, Word, 3500), Some(7));
        m.write(WAKE + 0x14, Word, u32::MAX, 3501).unwrap();
        assert!(m.wakeup_requested());
        m.write(RTC + 8, Word, 0x2000, 3502).unwrap();
        assert!(!m.wakeup_requested());
    }
}
#[test]
fn wake_on_rtc_compare_and_nmi_overrun_are_separate_from_external_interrupts() {
    let mut m = board();
    m.write(RTC + 4, Word, 0x80011000, 0).unwrap();
    m.advance(512000);
    assert_eq!(m.wake_flags(), 1 << 20);
    m.write(RTC + 8, Word, 0x20000000, 512000).unwrap();
    assert!(!m.wakeup_requested());
    m.write(WAKE + 8, Word, 0x16000000, 512000).unwrap();
    m.drive_pin(72, true);
    m.drive_pin(72, false);
    assert!(m.wakeup_requested());
    assert_eq!(m.peek(WAKE, Word), Some(0xc0000000));
    m.write(WAKE, Word, 1 << 31, 512001).unwrap();
    assert!(m.wakeup_requested());
    m.write(WAKE, Word, 1 << 30, 512002).unwrap();
    assert!(!m.wakeup_requested());
}

#[test]
fn a_requested_rtc_gate_does_not_synthesize_an_unpowered_fast_source() {
    for firc in [false, true] {
        let mut m = board();
        m.write(RTC + 4, Word, 0x8000a004, 0).unwrap();
        m.write(ME + 0xa0, Word, 0x2000, 0).unwrap();
        if firc {
            m.write(ME + 0x54, Word, 0x0085001f, 0).unwrap();
        }
        suspend(&mut m, 0);
        m.advance(1);
        assert_eq!(m.deadline(), if firc { 28 } else { u64::MAX });
        m.advance(28);
        assert_eq!(m.wakeup_requested(), firc);
    }
}
