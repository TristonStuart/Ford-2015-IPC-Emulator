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

fn command(c: &mut Eeprom, cmd: u32, data: Option<u16>, now: u64) {
    c.select(true, now);
    let n = if data.is_some() { 29 } else { 13 };
    let op = if let Some(word) = data {
        cmd << 16 | u32::from(word)
    } else {
        cmd
    };
    for i in (0..n).rev() {
        c.clock(false, false, now);
        c.clock(true, op >> i & 1 != 0, now)
    }
    c.select(false, now)
}

#[test]
fn enabled_operation_commits_at_its_original_deadline_across_snapshot() {
    use ipc_core::fr33::eeprom::{Operation, Phase};
    let mut chip = Eeprom::new(None);
    chip.set_tracing(true);
    command(&mut chip, 0x1405, Some(0x5432), 1);
    command(&mut chip, 0x1300, None, 2);
    chip.set_cycle_us(5_000);
    command(&mut chip, 0x1405, Some(0x5432), 8);
    assert_eq!(chip.busy_until(), Some(320008));
    let mut restored = chip.clone();
    chip.set_cycle_us(0);
    chip.advance(320007);
    let before = chip.snapshot(Encoding::Physical);
    assert_eq!(before, [255; CHIP_SIZE]);
    chip.advance(325000);
    restored.advance(320008);
    assert_eq!(
        restored.snapshot(Encoding::Physical),
        chip.snapshot(Encoding::Physical)
    );
    assert_eq!(restored.transactions(), chip.transactions());
    let events: Vec<_> = chip.drain_transactions().collect();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0].phase, Phase::Disabled);
    assert_eq!(events[1].operation, Operation::WriteEnable);
    assert_eq!(events[2].phase, Phase::Start);
    assert_eq!(events[3].phase, Phase::Commit);
    assert_eq!(events[3].word, Some(5));
    assert_eq!((events[3].tick, events[3].changed), (320008, 1));
    assert!(chip.transactions().unwrap().is_empty());
    command(&mut chip, 0x1405, Some(0x5432), 325001);
    assert_eq!(chip.busy_until(), None);
    assert_eq!(chip.transactions().unwrap()[1].changed, 0);
    assert_eq!(chip.counts.writes, 2);
    assert_eq!(restored.counts.writes, 1)
}

#[test]
fn array_erase_write_disable_and_complete_word_cycles_are_independent() {
    let mut c = Eeprom::new(None);
    c.set_cycle_us(1);
    c.set_tracing(true);
    command(&mut c, 0x1300, None, 0);
    command(&mut c, 0x1100, Some(0x1234), 1);
    assert_eq!(c.snapshot(Encoding::Physical), [255; CHIP_SIZE]);
    c.advance(65);
    assert_eq!(c.transactions().unwrap()[2].changed, 1024);
    assert!(
        c.snapshot(Encoding::Physical)
            .as_chunks::<2>()
            .0
            .iter()
            .all(|&word| word == [0x12, 0x34])
    );
    command(&mut c, 0x1fff, None, 66);
    c.advance(130);
    assert_eq!(
        &c.snapshot(Encoding::Physical)[2044..],
        &[0x12, 0x34, 255, 255]
    );
    command(&mut c, 0x1200, None, 131);
    c.advance(195);
    assert_eq!(c.transactions().unwrap().last().unwrap().changed, 1023);
    assert_eq!(c.snapshot(Encoding::Logical), [0; CHIP_SIZE]);
    command(&mut c, 0x1000, None, 196);
    command(&mut c, 0x1400, Some(0), 197);
    assert_eq!(c.busy_until(), None);
    assert_eq!((c.counts.writes, c.counts.erases), (1, 2))
}
#[test]
fn observation_is_optional_and_incomplete_write_never_commits() {
    let mut a = Eeprom::new(None);
    let mut b = a.clone();
    b.set_tracing(true);
    for c in [&mut a, &mut b] {
        command(c, 0x1300, None, 0);
        command(c, 0x1400, None, 0);
        c.select(true, 0);
        bits(c, 0x1800, 13);
        assert_eq!(read(c), 0xffff);
        c.select(false, 0);
        c.advance(500000);
        assert_eq!(c.counts.writes, 0);
    }
    assert!(a.transactions().is_none());
    assert_eq!(b.transactions().unwrap().len(), 2);
    assert_eq!(a.counts, b.counts);
    assert_eq!(a.snapshot(Encoding::Logical), b.snapshot(Encoding::Logical))
}
