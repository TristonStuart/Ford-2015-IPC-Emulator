use images::{CHIP_SIZE, Encoding};
use ipc_core::fr33::eeprom::Eeprom;

fn bits(chip: &mut Eeprom, word: u32, n: u8) {
    for shift in (0..n).rev() {
        chip.clock(false, false, 0);
        chip.clock(true, (word >> shift) & 1 != 0, 0);
    }
}
fn read(chip: &mut Eeprom) -> u16 {
    let mut v = 0;
    for _ in 0..16 {
        bits(chip, 0, 1);
        v = v << 1 | u16::from(chip.data_out());
    }
    v
}
#[test]
fn sequential_reads_wrap_at_1024_words() {
    let mut source = [0; CHIP_SIZE];
    source[..2].copy_from_slice(&[0x12, 0x34]);
    source[2046..].copy_from_slice(&[0xab, 0xcd]);
    let mut chip = Eeprom::new(Some(&source));
    chip.select(true, 0);
    bits(&mut chip, 0x1bff, 13);
    assert!(!chip.data_out());
    assert_eq!(read(&mut chip), 0xabcd);
    assert_eq!(read(&mut chip), 0x1234);
    assert_eq!(chip.counts.reads, 2);
}
#[test]
fn enable_latch_busy_and_commit_are_separate() {
    let mut chip = Eeprom::new(None);
    let write = |chip: &mut Eeprom| {
        chip.select(true, 0);
        bits(chip, 0x1400, 13);
        bits(chip, 0x1234, 16);
        chip.select(false, 0)
    };
    write(&mut chip);
    assert_eq!(chip.busy_until(), None);
    chip.select(true, 0);
    bits(&mut chip, 0x1300, 13);
    chip.select(false, 0);
    write(&mut chip);
    chip.select(true, 0);
    assert!(!chip.data_out());
    chip.advance(127999);
    assert_eq!(chip.counts.writes, 0);
    chip.advance(128000);
    assert!(chip.data_out());
    assert_eq!(chip.counts.writes, 1);
    assert_eq!(&chip.snapshot(Encoding::Logical)[..2], &[0xed, 0xcb]);
}
