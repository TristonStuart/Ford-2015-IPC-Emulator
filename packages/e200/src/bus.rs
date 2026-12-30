//! The CPU asks the connected board for whole big-endian values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Width {
    Byte = 1,
    Half = 2,
    Word = 4,
}

impl Width {
    pub const fn mask(self) -> u32 {
        match self {
            Self::Byte => 0xff,
            Self::Half => 0xffff,
            Self::Word => u32::MAX,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Fetch,
    Read,
    Write,
}

/// Simulator stops are distinct from exceptions raised inside the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    Unmapped,
    Alignment,
    ReadOnly,
    UnsupportedRegister,
    /// A modeled peripheral asserted a transfer error on the bus.
    TransferError,
    UnsupportedDma,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusFault {
    pub address: u32,
    pub width: Width,
    pub access: Access,
    pub kind: FaultKind,
}
pub trait Bus {
    fn fetch16(&self, address: u32) -> Result<u16, BusFault>;
    fn read(&mut self, address: u32, width: Width) -> Result<u32, BusFault>;
    fn write(&mut self, address: u32, width: Width, value: u32) -> Result<(), BusFault>;
}
