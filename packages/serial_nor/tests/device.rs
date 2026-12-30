use serial_nor::{Device, Erase, Page, Phase, SIZE, Timing};
use std::sync::Arc;

fn page(a: u32, bytes: &[u8]) -> Page {
    let mut data = Page::new(a);
    data.push(bytes);
    data
}
#[test]
fn write_enable_and_busy_are_visible_without_exposing_uncommitted_data() {
    let timing = Timing::nominal(64_000_000);
    let mut device = Device::blank(timing);
    assert_eq!(device.status(), 0);
    assert!(!device.program(5, page(0, &[0x5a])));
    assert_eq!(device.deadline(), None);
    assert!(device.write_enable(true));
    assert_eq!(device.status(), 2);
    assert!(device.program(10, page(0, &[0x5a])));
    assert_eq!(device.status(), 3);
    assert_eq!(device.phase(), Phase::Program);
    assert_eq!(device.deadline(), Some(44810));
    assert!(!device.erase(11, 0, Erase::Sector));
    assert!(!device.write_enable(false));
    assert!(!device.attach(Arc::from([1u8])));
    assert!(!device.advance(44809));
    let mut copy = device.clone();
    assert!(device.advance(44810));
    assert_eq!(copy.committed()[0], 0xff);
    assert_eq!(device.committed()[0], 0x5a);
    assert_eq!(device.status(), 0);
    assert_eq!(device.activity().ignored, 3);
    assert!(copy.advance(1_000_000));
    assert_eq!(device.activity(), copy.activity());
    assert_eq!(copy.activity().last_change, Some(44810));
    assert_eq!(copy.activity().changed_bytes, 1);
}

#[test]
fn last_lane_wins_on_wrap_then_only_one_to_zero_transitions_are_committed() {
    let mut device = Device::blank(Timing::nominal(1_000_000));
    let mut latch = Page::new(0x1fe);
    latch.push(&[0xaa; 256]);
    latch.push(&[0x39, 0x21, 0x18, 0x42]);
    device.write_enable(true);
    device.program(0, latch);
    device.advance(700);
    let out = device.committed();
    assert_eq!(&out[0xfe..0x103], &[0xff, 0xff, 0x18, 0x42, 0xaa]);
    assert_eq!(&out[0x1fd..0x201], &[0xaa, 0x39, 0x21, 0xff]);
    device.write_enable(true);
    device.program(701, page(0x1fd, &[0x55, 0xff]));
    device.advance(1401);
    assert_eq!(&device.committed()[0x1fd..0x1ff], &[0, 0x39]);
    assert_eq!(device.activity().programs, 2);
    assert_eq!(device.activity().changed_bytes, 257);
}

#[test]
fn erase_uses_its_own_alignment_timing_and_copy_of_the_source() {
    let initial: Arc<[u8]> = vec![0x24; SIZE].into();
    for (unit, n, elapsed) in [
        (Erase::Sector, 4096, 45000),
        (Erase::Block32, 32768, 120000),
        (Erase::Block64, 65536, 150000),
        (Erase::Chip, SIZE, 40_000_000),
    ] {
        let mut device = Device::blank(Timing::nominal(1_000_000));
        assert!(device.attach(initial.clone()));
        device.write_enable(true);
        assert!(device.erase(0, 0x21001, unit));
        assert_eq!(device.deadline(), Some(elapsed));
        assert_eq!(device.phase(), Phase::Erase(unit));
        device.advance(elapsed - 1);
        assert_eq!(device.committed()[0x21001], 0x24);
        device.advance(elapsed);
        assert_eq!(device.activity().changed_bytes, n as u64);
        let p = 0x21001 / n * n;
        let data = device.committed();
        assert!(data[p..p + n].iter().all(|&v| v == 0xff));
        if p != 0 {
            assert_eq!(data[p - 1], 0x24)
        }
        if p + n < SIZE {
            assert_eq!(data[p + n], 0x24)
        }
        assert_eq!(initial[0x21001], 0x24);
    }
}
