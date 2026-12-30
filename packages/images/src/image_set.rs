pub const PROGRAM_SIZE: usize = 0x10_0000;
pub const PBL_SIZE: usize = 0x8000;
pub const DATA_SIZE: usize = 0x100_0000;
pub const DATA_FLASH_SIZE: usize = 65536;
pub const CHIP_SIZE: usize = 2048;
/// PXD10RM tables 2-1 and 6-1. The implementation describes 8 KiB
/// of ROM at the beginning of a 16 KiB address window.
pub const BOOT_ROM_SIZE: usize = 8192;
pub const BOOT_WINDOW_SIZE: usize = 16384;
pub const BOOT_WINDOW_BASE: u32 = 0xffffc000;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Encoding {
    Physical,
    Logical,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Boot {
    Reset,
    Application,
}
impl Boot {
    /// Byte location of the selected entry word within the complete
    /// user code image. Re-read this location on subsequent resets.
    pub const fn entry_offset(self) -> usize {
        match self {
            Self::Reset => 4,
            Self::Application => PROGRAM_SIZE - 12,
        }
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Slot {
    Pbl,
    Application,
    Graphics,
    DataFlash,
    Eeprom(Encoding),
    BootRom,
}
impl Slot {
    pub const fn capacity(self) -> usize {
        match self {
            Self::Pbl => PBL_SIZE,
            Self::Application => PROGRAM_SIZE - PBL_SIZE,
            Self::Graphics => DATA_SIZE,
            Self::DataFlash => DATA_FLASH_SIZE,
            Self::Eeprom(_) => CHIP_SIZE,
            Self::BootRom => BOOT_WINDOW_SIZE,
        }
    }
    pub const fn index(self) -> usize {
        match self {
            Self::Pbl => 0,
            Self::Application => 1,
            Self::Graphics => 2,
            Self::DataFlash => 3,
            Self::Eeprom(_) => 4,
            Self::BootRom => 5,
        }
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ImageError {
    Size(Slot, usize),
    Duplicate(Slot),
    Missing(Slot),
    ConflictingMode,
}
impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Size(s, n) => write!(
                f,
                "{s:?} has {n} bytes. Expected {}{}",
                s.capacity(),
                match s {
                    Slot::Graphics => " or 16777200",
                    Slot::BootRom => " or 8192",
                    _ => "",
                }
            ),
            Self::Duplicate(s) => write!(f, "duplicate image for {s:?}"),
            Self::Missing(s) => write!(f, "missing {s:?} image"),
            Self::ConflictingMode => write!(
                f,
                "application-only mode cannot be combined with a supplied PBL"
            ),
        }
    }
}
impl std::error::Error for ImageError {}

#[derive(Clone, Default)]
pub struct ImageSet {
    slots: [Option<Vec<u8>>; 6],
}
impl ImageSet {
    pub fn put(&mut self, slot: Slot, input: &[u8]) -> Result<(), ImageError> {
        let dst = &mut self.slots[slot.index()];
        if dst.is_some() {
            return Err(ImageError::Duplicate(slot));
        }
        if input.len() != slot.capacity()
            && !(slot == Slot::Graphics && input.len() == DATA_SIZE - 16)
            && !(slot == Slot::BootRom && input.len() == BOOT_ROM_SIZE)
        {
            return Err(ImageError::Size(slot, input.len()));
        }
        let mut data = input.to_vec();
        if slot == Slot::Eeprom(Encoding::Logical) {
            for v in &mut data {
                *v = !*v
            }
        }
        *dst = Some(data);
        Ok(())
    }

    /// Always returns physical-order EEPROM bytes, even for logical input.
    pub fn get(&self, slot: Slot) -> Option<&[u8]> {
        self.slots[slot.index()].as_deref()
    }

    /// The two experiments are mutually exclusive. A supplied image is never
    /// repaired or replaced after an unsuccessful startup.
    pub fn entry(&self, mode: Boot) -> Result<u32, ImageError> {
        let (slot, offset) = match mode {
            Boot::Reset => (Slot::Pbl, mode.entry_offset()),
            Boot::Application => {
                if self.get(Slot::Pbl).is_some() {
                    return Err(ImageError::ConflictingMode);
                }
                (Slot::Application, mode.entry_offset() - PBL_SIZE)
            }
        };
        let data = self.get(slot).ok_or(ImageError::Missing(slot))?;
        Ok(u32::from_be_bytes(
            data[offset..offset + 4].try_into().unwrap(),
        ))
    }
}
