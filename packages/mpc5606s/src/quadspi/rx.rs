//! Serial-mode circular receive buffer. PXD10RM 30.4.3.14–15,
//! 30.4.4.3, 30.5.3.3 and 30.5.3.5.2. The individual data registers
//! stay in fixed physical slots. Only the AHB drain window follows head.
use super::{FLAGS, RBDR, RBSR, RX_WINDOW, RXNE, STATUS};
use crate::registers::Registers;
use e200::Width;
const FULL: u32 = 1 << 19;
const SLOTS: usize = 15;

#[derive(Clone, Default)]
pub(super) struct Buffer {
    head: usize,
    words: usize,
    valid: [u8; SLOTS],
    bytes: u8,
    drained: u16,
}
impl Buffer {
    pub fn len(&self) -> u8 {
        self.bytes
    }
    pub fn clear(&mut self, r: &mut Registers) {
        *self = Self::default();
        self.update(r)
    }
    fn update(&self, r: &mut Registers) {
        r.put(
            RBSR,
            (u32::from(self.drained) << 16) | (u32::from(self.bytes) << 8),
        );
        let ready = if self.words == 0 { 0 } else { RXNE };
        let full = if self.words == SLOTS { FULL } else { 0 };
        r.put(STATUS, (r.word(STATUS) & !(FULL | RXNE)) | ready | full);
        r.put(FLAGS, (r.word(FLAGS) & !RXNE) | ready);
    }
    pub fn window(&self, r: &Registers, address: u32, width: Width) -> Option<u32> {
        if !(RX_WINDOW..RX_WINDOW + 4).contains(&address) || address - RX_WINDOW + width as u32 > 4
        {
            return None;
        }
        if self.words == 0 {
            return Some(0);
        }
        Some(r.read(RBDR + 4 * self.head as u32 + (address - RX_WINDOW), width))
    }
    pub fn push(&mut self, r: &mut Registers, word: u32, bytes: u8) -> bool {
        if self.words == SLOTS {
            return false;
        }
        let slot = (self.head + self.words) % SLOTS;
        r.put(RBDR + 4 * slot as u32, word);
        self.valid[slot] = bytes;
        self.words += 1;
        self.bytes += bytes;
        self.update(r);
        true
    }
    pub fn pop(&mut self, r: &mut Registers) -> bool {
        if self.words == 0 {
            return false;
        }
        // [ASSUMPTION QSPI-04] Keep actual byte occupancy for a
        // partial word. Each successful drain advances RDCTR by four.
        self.bytes -= self.valid[self.head];
        self.drained = self.drained.wrapping_add(4);
        self.head = (self.head + 1) % SLOTS;
        self.words -= 1;
        self.update(r);
        true
    }
}
