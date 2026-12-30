//! Master port, selected target, and LED output exercised together.
use e200::Width::Byte;
use i2c_bus::pca995x::Driver;
use mpc5606s::{Coverage, Peripherals, ResetCause};
const PORT: u32 = 0xffe34000;
fn board() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    assert!(m.attach_i2c_device(1, 0x60, Driver::default()));
    assert!(m.attach_i2c_device(1, 0x61, Driver::default()));
    assert!(!m.attach_i2c(1, 0x61, [1; 256]));
    m.write(PORT + 2, Byte, 0, 0).unwrap();
    m
}
fn send(m: &mut Peripherals, at: u64, bytes: &[u8]) -> u64 {
    m.write(PORT + 2, Byte, 0x30, at).unwrap();
    let mut tick = at;
    for &b in bytes {
        m.write(PORT + 4, Byte, b.into(), tick).unwrap();
        assert_eq!(m.deadline(), tick + 720);
        m.advance(tick + 719);
        assert_eq!(m.peek(PORT + 3, Byte).unwrap() & 128, 0);
        tick += 720;
        m.advance(tick);
        assert_eq!(m.peek(PORT + 3, Byte).unwrap() & 129, 128);
    }
    tick
}
fn stop(m: &mut Peripherals, tick: u64) {
    m.write(PORT + 2, Byte, 0x10, tick).unwrap();
}
fn output(m: &Peripherals, id: u8) -> u16 {
    m.i2c_bus(1)
        .unwrap()
        .device::<Driver>(id)
        .unwrap()
        .output(0, 0, 1)
        .unwrap()
        .drive
}
#[test]
fn a_broadcast_group_program_is_latched_at_stop_and_an_interrupted_write_is_not() {
    let mut m = board();
    let t = send(&mut m, 0, &[0xe0, 0x43, 255]);
    stop(&mut m, t);
    let t = send(&mut m, t, &[0xe0, 2, 2]);
    stop(&mut m, t);
    let t = send(&mut m, t, &[0xc0, 0x8a, 64, 33]);
    assert_eq!(output(&m, 0x60), 0);
    let mut reset = m.clone();
    reset.reset_at(ResetCause::Host, t);
    stop(&mut m, t);
    assert_eq!(output(&m, 0x60), 16384);
    assert_eq!(output(&m, 0x61), 0);
    assert_eq!(output(&reset, 0x60), 0);
    let t = send(&mut m, t, &[0xec, 0x42, 127]);
    stop(&mut m, t);
    assert_eq!(output(&m, 0x60), 32512);
    assert_eq!(output(&m, 0x61), 32512);
    m.reset_at(ResetCause::Host, t + 1);
    assert_eq!(output(&m, 0x60), 32512);
    let stats = m.i2c_activity(1).unwrap();
    assert_eq!(
        (stats.starts, stats.stops, stats.bytes, stats.nacks),
        (4, 4, 13, 0)
    );
}
#[test]
fn a_repeated_start_can_read_the_selected_register_via_the_timed_master() {
    let mut m = board();
    let t = send(&mut m, 0, &[0xc0, 10, 0x3b]);
    stop(&mut m, t);
    let t = send(&mut m, t, &[0xc0, 10]);
    m.write(PORT + 2, Byte, 0x34, t).unwrap();
    m.write(PORT + 4, Byte, 0xc1, t).unwrap();
    m.advance(t + 720);
    m.write(PORT + 2, Byte, 0x28, t + 720).unwrap();
    m.read(PORT + 4, Byte, t + 720).unwrap();
    m.advance(t + 1440);
    assert_eq!(m.peek(PORT + 4, Byte), Some(0x3b));
    stop(&mut m, t + 1440);
    assert_eq!(m.read(PORT + 4, Byte, t + 1440).unwrap(), 0x3b);
}
