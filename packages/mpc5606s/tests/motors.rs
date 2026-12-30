use e200::Width::*;
use mpc5606s::{Coverage, Peripherals};
const SMC: u32 = 0xffe60000;
const SSD: u32 = 0xffe61000;
const INTC: u32 = 0xfff48000;
fn driver() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(SMC + 2, Half, 64, 0).unwrap();
    for i in 0..2 {
        m.write(SMC + 16 + i, Byte, 0xd0, 0).unwrap();
    }
    m
}
#[test]
fn coil_pair_waits_for_odd_write_and_next_period() {
    let mut m = driver();
    m.write(SMC + 32, Half, 64, 0).unwrap();
    assert_eq!(m.deadline(), 256);
    m.advance(256);
    assert_eq!(m.motors()[0].updates, 0);
    m.write(SMC + 34, Half, 0, 257).unwrap();
    m.advance(511);
    assert_eq!(m.motors()[0].phase, None);
    m.advance(512);
    assert_eq!(m.motors()[0].phase, Some(0));
    m.write(SMC + 32, Half, 0, 520).unwrap();
    m.advance(768);
    assert_eq!(m.motors()[0].coils, [64, 0]);
    m.write(SMC + 34, Half, 64, 770).unwrap();
    m.advance(1024);
    assert_eq!(m.motors()[0].position, 128);
}
#[test]
fn real_signed_vector_phases_wrap_and_obey_lower_stop() {
    let mut m = driver();
    let samples = [
        (0x00400000, 0),
        (0x00008040, 0),
        (0x00400000, 128),
        (0x00000040, 256),
        (0x80400000, 384),
        (0x00008040, 512),
        (0x00400000, 640),
    ];
    for (i, (vector, expected)) in samples.into_iter().enumerate() {
        let now = i as u64 * 256;
        m.write(SMC + 32, Word, vector, now).unwrap();
        m.advance(now + 256);
        assert_eq!(m.motors()[0].position, expected);
    }
    assert_eq!(m.motors()[0].peak, 640);
    assert_eq!(m.motors()[1].updates, 0);
}
#[test]
fn disabled_winding_and_zero_duty_do_not_create_position_updates() {
    let mut m = driver();
    m.write(SMC + 32, Word, 0x00400000, 0).unwrap();
    m.advance(256);
    m.write(SMC + 17, Byte, 0xc0, 256).unwrap();
    m.write(SMC + 32, Word, 0x87ff0000, 256).unwrap();
    m.advance(512);
    assert!(!m.motors()[0].energized);
    assert_eq!(m.motors()[0].position, 0);
    m.write(SMC + 17, Byte, 0xd0, 512).unwrap();
    m.write(SMC + 32, Word, 0, 512).unwrap();
    m.advance(768);
    assert_eq!(m.motors()[0].updates, 1);
}
#[test]
fn timer_prescale_latches_on_overflow_and_flag_is_w1c() {
    let mut m = driver();
    m.write(SMC, Byte, 0x40, 128).unwrap();
    assert_eq!(m.deadline(), 256);
    m.advance(256);
    assert_eq!(m.deadline(), 1280);
    assert_eq!(m.peek(SMC, Byte), Some(0x41));
    m.write(SMC, Byte, 0x41, 257).unwrap();
    assert_eq!(m.peek(SMC, Byte), Some(0x40));
    m.write(SMC + 2, Half, 0, 260).unwrap();
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn stall_detection_completes_and_interrupts_without_guest_status_reads() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(INTC, Word, 1, 0).unwrap();
    m.write(INTC + 8, Word, 0, 0).unwrap();
    m.write(INTC + 64 + 193, Byte, 6, 0).unwrap();
    m.write(SSD + 8, Half, 4, 0).unwrap();
    m.write(SSD + 10, Half, 6, 0).unwrap();
    m.write(SSD + 2, Half, 0xc0, 0).unwrap();
    m.write(SSD, Half, 0x8102, 0).unwrap();
    assert_eq!(m.deadline(), 128);
    assert_eq!(m.peek_at(SSD + 6, Half, 64), Some(2));
    m.advance(128);
    assert_eq!(m.interrupt(), Some(193));
    assert_eq!(m.peek_at(SSD, Half, 128), Some(0x122));
    assert_eq!(m.peek(SSD + 2, Half), Some(0x80c0));
    m.write(SSD + 2, Half, 0x80c0, 128).unwrap();
    m.write(INTC + 24, Word, 0, 128).unwrap();
    m.advance(320);
    assert_eq!(m.interrupt(), Some(193));
    assert_eq!(m.peek(SSD + 2, Half), Some(0x40c0));
    assert_eq!(m.peek(SSD + 4, Half), Some(0));
    assert_eq!(m.deadline(), u64::MAX);
}

#[test]
fn a_controller_reset_drops_the_bridge_and_preserves_physical_position() {
    let mut m = driver();
    m.write(SMC + 32, Word, 0x00400000, 0).unwrap();
    m.advance(256);
    m.write(SMC + 32, Word, 0x00000040, 257).unwrap();
    m.advance(512);
    let rotor = m.motors()[0];
    assert!(rotor.energized);
    assert_eq!(rotor.position, 128);
    m.reset_at(mpc5606s::ResetCause::Software, 512);
    let next = m.motors()[0];
    assert!(!next.energized);
    assert_eq!(next.coils, [0, 0]);
    assert_eq!(next.position, rotor.position);
    assert_eq!(next.phase, rotor.phase);
    assert_eq!(next.updates, rotor.updates);
    assert_eq!(m.peek(SMC + 32, Word), Some(0));
}
