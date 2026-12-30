//! PXD10RM Tables 17-1, 17-10 and 17-38. Code and data are
//! independent byte arrays. The two code banks share one address space.
pub const CODE_SIZE: usize = 1024 * 1024;
pub const DATA_SIZE: usize = 64 * 1024;
pub const DATA_BASE: u32 = 0x0080_0000;
pub(super) const DATA_CONTROL: u32 = 0xc3f8_c000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Bank {
    Code0,
    Data,
    Code1,
}

#[derive(Clone, Copy)]
pub(super) struct Sector {
    pub mask: u32,
    pub start: usize,
    pub size: usize,
    pub erase_ms: u64,
}
impl Sector {
    const fn new(index: u32, start_kib: usize, size_kib: usize) -> Self {
        // [ASSUMPTION FLASH-02] Nominal pre-program and erase time
        // per writable sector. No parallel high-voltage pulses.
        let erase_ms = match size_kib {
            16 => 300,
            32 => 400,
            128 => 800,
            _ => panic!("invalid geometry"),
        };
        Self {
            mask: 1 << index,
            start: start_kib * 1024,
            size: size_kib * 1024,
            erase_ms,
        }
    }
}
const LOWER: [Sector; 8] = [
    Sector::new(0, 0, 32),
    Sector::new(1, 32, 16),
    Sector::new(2, 48, 16),
    Sector::new(3, 64, 32),
    Sector::new(4, 96, 32),
    Sector::new(5, 128, 128),
    Sector::new(16, 256, 128),
    Sector::new(17, 384, 128),
];
const UPPER: [Sector; 4] = [
    Sector::new(0, 512, 128),
    Sector::new(1, 640, 128),
    Sector::new(16, 768, 128),
    Sector::new(17, 896, 128),
];
const DATA: [Sector; 4] = [
    Sector::new(0, 0, 16),
    Sector::new(1, 16, 16),
    Sector::new(2, 32, 16),
    Sector::new(3, 48, 16),
];

impl Bank {
    pub const ALL: [Bank; 3] = [Bank::Code0, Bank::Data, Bank::Code1];
    pub const fn for_address(addr: u32) -> Option<Self> {
        match addr {
            0..=0x0007_ffff => Some(Self::Code0),
            0x0008_0000..=0x000f_ffff => Some(Self::Code1),
            0x0080_0000..=0x0080_ffff => Some(Self::Data),
            _ => None,
        }
    }
    pub(crate) const fn register(addr: u32) -> Option<Self> {
        if addr & 3 != 0 || addr & 0x3fff > 24 {
            return None;
        }
        match addr & !0x3fff {
            super::FLASH0 => Some(Self::Code0),
            super::FLASH1 => Some(Self::Code1),
            DATA_CONTROL => Some(Self::Data),
            _ => None,
        }
    }
    pub const fn control(self) -> u32 {
        match self {
            Self::Code0 => super::FLASH0,
            Self::Code1 => super::FLASH1,
            Self::Data => DATA_CONTROL,
        }
    }
    pub(super) const fn idle_status(self) -> u32 {
        match self {
            Self::Code0 => 0x02200600,
            Self::Code1 => 0x02100600,
            Self::Data => 0x06600600,
        }
    }
    pub(super) const fn offset(self, addr: u32) -> usize {
        match self {
            Self::Data => (addr - DATA_BASE) as usize,
            _ => addr as usize,
        }
    }
    pub(super) const fn sectors(self) -> &'static [Sector] {
        match self {
            Self::Code0 => &LOWER,
            Self::Code1 => &UPPER,
            Self::Data => &DATA,
        }
    }
    pub(super) fn mask(self) -> u32 {
        self.sectors().iter().fold(0, |all, s| all | s.mask)
    }
    pub(super) fn sector(self, offset: usize) -> u32 {
        self.sectors()
            .iter()
            .find(|s| (s.start..s.start + s.size).contains(&offset))
            .expect("bank selected from physical array address")
            .mask
    }
    pub(super) fn erase_ms(self, selected: u32) -> u64 {
        let total: u64 = self
            .sectors()
            .iter()
            .filter(|s| selected & s.mask != 0)
            .map(|s| s.erase_ms)
            .sum();
        if total == 0 {
            self.sectors()[0].erase_ms
        } else {
            total
        }
    }
}
