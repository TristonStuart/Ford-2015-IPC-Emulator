#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Registers {
    pub gpr: [u32; 32],
    pub pc: u32,
    pub lr: u32,
    pub ctr: u32,
    pub msr: u32,
    pub xer: u32,
    pub cr: u32,
    pub srr0: u32,
    pub srr1: u32,
    pub csrr0: u32,
    pub csrr1: u32,
    pub dear: u32,
    pub esr: u32,
    pub mcsr: u32,
    pub ivpr: u32,
    pub sprg0: u32,
    pub sprg1: u32,
    pub pid: u32,
    pub dsrr0: u32,
    pub dsrr1: u32,
    pub hid0: u32,
    pub hid1: u32,
    pub bucsr: u32,
}

impl Registers {
    pub const EXTERNAL_ENABLE: u32 = 0x8000;
    pub const PROBLEM_STATE: u32 = 0x4000;
    pub const MACHINE_CHECK_ENABLE: u32 = 0x1000;
    pub const CARRY: u32 = 1 << 29;
    pub const OVERFLOW: u32 = 1 << 30;
    pub const SUMMARY_OVERFLOW: u32 = 1 << 31;
    pub(crate) fn record_overflow(&mut self, set: bool) {
        if set {
            self.xer |= Self::OVERFLOW | Self::SUMMARY_OVERFLOW
        } else {
            self.xer &= !Self::OVERFLOW
        }
    }
    pub fn flag(&self, bit: u8) -> bool {
        self.cr & (0x8000_0000 >> bit) != 0
    }
    pub(crate) fn set_carry(&mut self, set: bool) {
        self.xer = (self.xer & !Self::CARRY) | if set { Self::CARRY } else { 0 };
    }
    pub(crate) fn compare(&mut self, field: u8, order: core::cmp::Ordering) {
        use core::cmp::Ordering::*;
        let flags = match order {
            Less => 8,
            Greater => 4,
            Equal => 2,
        } | (self.xer >> 31);
        let shift = 28 - 4 * field;
        self.cr = (self.cr & !(15 << shift)) | flags << shift;
    }
}
