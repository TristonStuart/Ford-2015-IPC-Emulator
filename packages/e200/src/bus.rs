//! Big-endian transfers. Width is the number of active contiguous
//! byte lanes, not the encoded HSIZE of a split or unaligned access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Width {
    Byte = 1,
    Half = 2,
    /// One part of a word transfer that crosses a 32-bit boundary.
    Three = 3,
    Word = 4,
}

impl Width {
    pub const fn mask(self) -> u32 {
        match self {
            Self::Byte => 0xff,
            Self::Half => 0xffff,
            Self::Three => 0xffffff,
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
    /// A board image region has no supplied bytes for this address.
    MissingImage,
    Alignment,
    /// A core instruction requires an aligned operand (IVOR5).
    OperandAlignment,
    ReadOnly,
    UnsupportedRegister,
    /// A modeled peripheral asserted a transfer error on the bus.
    TransferError,
    /// The responding device has a scheduled completion. The host
    /// holds this transfer and retries it before the next retirement.
    WaitState,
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
    /// An instruction fetch is a live bus transaction. Like a data
    /// read it may hold the processor or signal a device interrupt.
    fn fetch16(&mut self, address: u32) -> Result<u16, BusFault>;
    fn read(&mut self, address: u32, width: Width) -> Result<u32, BusFault>;
    fn write(&mut self, address: u32, width: Width, value: u32) -> Result<(), BusFault>;
    /// Optional external reservation logic can remember the address or
    /// fail a conditional transfer without raising a bus exception.
    /// The default models an e200 with no external address comparison.
    fn load_reserved(&mut self, address: u32) -> Result<u32, BusFault> {
        self.read(address, Width::Word)
    }
    fn store_conditional(&mut self, address: u32, value: u32) -> Result<bool, BusFault> {
        self.write(address, Width::Word, value).map(|()| true)
    }
}
