use images::*;
#[test]
fn damaged_reset_vector_is_preserved() {
    let mut set = ImageSet::default();
    let pbl = vec![0xff; PBL_SIZE];
    set.put(Slot::Pbl, &pbl).unwrap();
    assert_eq!(set.entry(Boot::Reset), Ok(u32::MAX));
    assert_eq!(
        set.entry(Boot::Application),
        Err(ImageError::ConflictingMode)
    );
    assert_eq!(set.get(Slot::Pbl), Some(pbl.as_slice()));
}
#[test]
fn explicit_application_entry_and_absent_pbl() {
    let mut set = ImageSet::default();
    let n = Slot::Application.capacity();
    let mut exe = vec![0; n];
    exe[n - 12..n - 8].copy_from_slice(&0x8200u32.to_be_bytes());
    set.put(Slot::Application, &exe).unwrap();
    assert_eq!(set.entry(Boot::Reset), Err(ImageError::Missing(Slot::Pbl)));
    assert_eq!(set.entry(Boot::Application), Ok(0x8200));
}
#[test]
fn eeprom_is_converted_once_without_mutating_input() {
    let mut set = ImageSet::default();
    let mut original = [0x34; CHIP_SIZE];
    original[0] = 0x12;
    let slot = Slot::Eeprom(Encoding::Logical);
    assert!(set.put(slot, &original[1..]).is_err());
    set.put(slot, &original).unwrap();
    assert_eq!(&set.get(slot).unwrap()[..2], &[0xed, 0xcb]);
    assert_eq!(original[0], 0x12);
    assert!(
        set.put(Slot::Eeprom(Encoding::Physical), &original)
            .is_err()
    );
}
