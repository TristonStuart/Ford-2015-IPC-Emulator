//! The board caches the earliest device deadline. A guest read can
//! cancel a pending grant, while a passive debugger read cannot.
use super::*;
use Width::{Byte, Word};

#[test]
fn consuming_either_adc_group_before_dma_acceptance_removes_the_cached_deadline() {
    const ADC: u32 = 0xffe0_0000;
    const DMA: u32 = 0xfff4_4000;
    for (group, data) in [(0, ADC + 0x180), (4, ADC + 0x200)] {
        let mut b = Board::new(&ImageSet::default(), Coverage::Strict, Default::default());
        b.mcu = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
        b.write(ADC, Word, 0).unwrap();
        b.write(ADC + 0xa8 + group, Word, 1).unwrap();
        b.write(ADC + 0x40, Word, 3).unwrap();
        b.write(ADC + 0x48 + group, Word, 1).unwrap();
        b.write(0xfffd_c000, Byte, 128 | 51).unwrap();
        b.write(DMA + 24, Byte, 0).unwrap();
        b.write(ADC, Word, 1 << 24).unwrap();
        b.tick(26).unwrap();
        assert_eq!(b.now, 104);
        assert_eq!(b.peek(DMA + 52, Word), Some(1));
        assert_eq!(b.next, 112);
        assert_ne!(b.peek(data, Word).unwrap() & (1 << 19), 0);
        assert_eq!(b.mcu.deadline(), 112);
        b.read(data, Word).unwrap();
        assert_eq!(b.peek(DMA + 52, Word), Some(0));
        assert_eq!(b.mcu.deadline(), u64::MAX);
        assert_eq!(b.next, b.mcu.deadline(), "ADC group offset {group}");
        assert!(b.tick(2).unwrap().is_none());
    }
}

#[test]
fn reads_report_rescheduling_at_the_device_that_owns_the_operation() {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    for (a, w, refresh) in [
        (0, Word, false),           // Idle code flash
        (0x0080_0000, Word, false), // Idle data flash
        (0xffe0_0010, Word, false), // ADC status
        (0xffe0_01c0, Word, true),  // Last internal result
        (0xffe0_021c, Word, true),  // Last external result
        (0xffe3_4003, Byte, false), // I2C1 status
        (0xffe3_4004, Byte, true),  // I2C1 receive data
        (0xfff9_002c, Word, false), // DSPI0 status
        (0xfff9_0038, Word, true),  // DSPI0 pop
    ] {
        let access = m.read_scheduled(a, w, 0);
        assert!(access.value.is_ok(), "{a:#x}");
        assert_eq!(access.refresh_deadline, refresh, "{a:#x}");
    }
}
