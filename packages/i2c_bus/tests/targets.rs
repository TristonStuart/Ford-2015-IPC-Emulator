use i2c_bus::{
    Bus, Device, RegisterFile,
    pca995x::{Driver, Mode},
};

fn pair() -> Bus {
    let mut bus = Bus::default();
    assert!(bus.attach(0x60, Driver::default()));
    assert!(bus.attach(0x61, Driver::default()));
    bus
}
fn write(bus: &mut Bus, address: u8, bytes: &[u8]) {
    assert!(bus.address(address << 1));
    for &b in bytes {
        assert!(bus.write(b))
    }
    bus.stop();
}
fn level(bus: &Bus, at: u8, index: usize) -> u16 {
    bus.device::<Driver>(at)
        .unwrap()
        .output(index, 0, 64_000_000)
        .unwrap()
        .drive
}
#[test]
fn the_register_fixture_wraps_and_an_unaddressed_read_has_no_sender() {
    let mut b = Bus::default();
    assert!(!b.attach(128, RegisterFile::new([0; 256])));
    assert!(b.attach(20, RegisterFile::new([0; 256])));
    assert!(!b.attach(20, Driver::default()));
    assert!(!b.address(0xff));
    assert_eq!(b.read(), None);
    b.stop();
    write(&mut b, 20, &[255, 1, 2]);
    assert!(b.address(40));
    assert!(b.write(255));
    assert!(b.address(41));
    assert_eq!(b.read(), Some(1));
    let mut snapshot = b.clone();
    assert_eq!(b.read(), Some(2));
    assert_eq!(snapshot.read(), Some(2));
    snapshot.stop();
    write(&mut snapshot, 20, &[0, 3]);
    assert_eq!(b.device::<RegisterFile>(20).unwrap().bytes[0], 2);
}
#[test]
fn group_writes_reach_both_devices_and_shared_reads_are_wired_and() {
    let mut b = pair();
    write(&mut b, 0x70, &[0x43, 255]);
    write(&mut b, 0x76, &[0x42, 128]);
    write(&mut b, 0x60, &[2, 0b11100100]);
    assert_eq!(level(&b, 0x60, 0), 0);
    assert_eq!(level(&b, 0x60, 1), 65535);
    assert_eq!(level(&b, 0x60, 2), 32768);
    assert_eq!(level(&b, 0x60, 3), 128 * 255);
    assert_eq!(level(&b, 0x61, 1), 0);
    assert_eq!(b.device::<Driver>(0x61).unwrap().register(0x19), Some(128));
    write(&mut b, 0x61, &[2, 2]);
    write(&mut b, 0x60, &[0, 0]);
    write(&mut b, 0x70, &[0x42, 47]);
    assert_eq!(level(&b, 0x61, 0), 47 * 256);
    assert_eq!(level(&b, 0x60, 2), 32768);
    #[derive(Clone)]
    struct Reader(u8);
    impl Device for Reader {
        fn accepts(&self, _: u8, a: u8, read: bool) -> bool {
            read && a == 12
        }
        fn begin(&mut self, _: u8, _: bool) {}
        fn write(&mut self, _: u8) -> bool {
            false
        }
        fn read(&mut self) -> u8 {
            self.0
        }
    }
    b.attach(12, Reader(0xc3));
    b.attach(13, Reader(0xf0));
    assert!(b.address(25));
    assert_eq!(b.read(), Some(0xc0));
}
#[test]
fn output_change_on_stop_on_ack_and_abort_are_distinct() {
    let mut b = pair();
    write(&mut b, 0x60, &[0x43, 255]);
    write(&mut b, 0x60, &[2, 2]);
    assert!(b.address(0xc0));
    assert!(b.write(10));
    assert!(b.write(100));
    let mut aborted = b.clone();
    assert_eq!(level(&b, 0x60, 0), 0);
    b.stop();
    assert_eq!(level(&b, 0x60, 0), 25600);
    aborted.abort();
    assert_eq!(level(&aborted, 0x60, 0), 0);
    assert_eq!(
        aborted.device::<Driver>(0x60).unwrap().register(10),
        Some(0)
    );
    write(&mut b, 0x60, &[1, 8]);
    assert!(b.address(0xc0));
    assert!(b.write(10));
    assert!(b.write(70));
    assert_eq!(level(&b, 0x60, 0), 70 * 256);
    b.abort();
    assert_eq!(level(&b, 0x60, 0), 70 * 256);
}
#[test]
fn pointer_modes_follow_pwm_group_and_current_wrap_rules() {
    for (mode, top, first) in [
        (0, 0x41, 0),
        (0x20, 0x19, 0x0a),
        (0x40, 0x31, 0),
        (0x60, 0x19, 8),
    ] {
        let mut b = pair();
        write(&mut b, 0x60, &[0, mode]);
        write(&mut b, 0x60, &[top | 128, 13, 19]);
        let driver = b.device::<Driver>(0x60).unwrap();
        assert_eq!(driver.register(first).unwrap() & 127, 19);
    }
    let mut b = pair();
    write(&mut b, 0x60, &[0x8a, 3, 9, 11]);
    assert!(b.address(0xc0));
    assert!(b.write(0x8a));
    assert!(b.address(0xc1));
    assert_eq!([b.read(), b.read(), b.read()], [Some(3), Some(9), Some(11)]);
    b.stop();
    write(&mut b, 0x60, &[10, 2, 4]);
    assert_eq!(b.device::<Driver>(0x60).unwrap().register(10), Some(4));
}
#[test]
fn only_a_complete_general_call_resets_the_pair() {
    let mut b = pair();
    write(&mut b, 0x70, &[0x43, 85]);
    write(&mut b, 0x70, &[2, 1]);
    assert!(!b.address(1));
    assert!(b.address(0));
    assert!(b.write(6));
    assert!(!b.write(6));
    b.stop();
    assert_eq!(level(&b, 0x60, 0), 85 * 257);
    assert!(b.address(0));
    assert!(b.write(6));
    assert!(b.address(0xc1));
    b.stop();
    assert_eq!(level(&b, 0x61, 0), 85 * 257);
    write(&mut b, 0, &[6]);
    assert_eq!(level(&b, 0x60, 0), 0);
    assert_eq!(level(&b, 0x61, 0), 0);
}
#[test]
fn blink_uses_reference_time_and_sleep_preserves_the_programmed_values() {
    let mut b = pair();
    write(&mut b, 0x60, &[2, 3]);
    write(&mut b, 0x60, &[0x43, 255]);
    write(&mut b, 0x60, &[0x42, 64]);
    write(&mut b, 0x60, &[0x88, 128, 0]);
    write(&mut b, 0x60, &[1, 0x20]);
    let d = b.device::<Driver>(0x60).unwrap();
    let out = |cycles| d.output(0, cycles, 8_000_000).unwrap();
    assert_eq!(out(0).mode, Mode::Group);
    assert_eq!(out(262143).drive, 16384);
    assert_eq!(out(262144).drive, 0);
    assert_eq!(out(524288).drive, 16384);
    write(&mut b, 0x60, &[0, 16]);
    assert_eq!(level(&b, 0x60, 0), 0);
    write(&mut b, 0x60, &[0, 0]);
    assert_eq!(level(&b, 0x60, 0), 16384);
}
