//! Receive-only Winbond command timing (PXD10RM 30.7.1).
//! Count data lanes separately from instruction, address and dummy clocks.
use super::{NEVER, REFERENCE_HZ};

#[derive(Clone, Copy)]
pub(super) struct Transfer {
    pub opcode: u8,
    pub address: u32,
    pub remaining: u16,
    start: u64,
    clock: u32,
    clocks: u64,
    clocks_per_byte: u64,
}
impl Transfer {
    pub fn read(
        icr: u32,
        address: u32,
        quad_enabled: bool,
        now: u64,
        hz: u32,
        half: bool,
    ) -> Option<Self> {
        let opcode = icr as u8;
        let (prefix, per_byte) = match opcode {
            0x05 | 0x35 => (8, 8),
            0x03 => (32, 8),
            0x0b => (40, 8),
            0x3b => (40, 4),
            0xbb => (24, 4),
            0x6b if quad_enabled => (40, 2),
            0xeb if quad_enabled => (20, 2),
            _ => return None,
        };
        let size = (icr >> 16) as u16;
        // Table 30-53 gives status commands a two-bit byte count.
        // Ordinary data reads use the complete high halfword.
        if size == 0 || (matches!(opcode, 0x05 | 0x35) && size > 3) {
            return None;
        }
        let divider = if half && opcode == 0x03 { 2 } else { 1 };
        Some(Self {
            opcode,
            address: address & 0xff_ffff,
            remaining: size,
            start: now,
            clock: hz,
            clocks: prefix * divider,
            clocks_per_byte: per_byte * divider,
        })
    }
    pub fn count(self) -> u8 {
        self.remaining.min(4) as u8
    }
    /// Use cumulative clocks, avoiding repeated rounding on partial
    /// periods when the reference frequency is not an integer multiple.
    pub fn due(self) -> u64 {
        if self.clock == 0 {
            return NEVER;
        }
        let edges = self.clocks + u64::from(self.count()) * self.clocks_per_byte;
        self.start
            .saturating_add((edges * REFERENCE_HZ).div_ceil(u64::from(self.clock)))
    }
    pub fn advance(&mut self, n: u8) {
        self.clocks += u64::from(n) * self.clocks_per_byte;
        self.address = (self.address + u32::from(n)) & 0xff_ffff;
        self.remaining -= u16::from(n);
    }
}
