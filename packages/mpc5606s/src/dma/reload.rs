//! Major-loop scatter/gather. Fetch the next 32-byte descriptor through
//! the same bus as payload data. No direct access to the board's RAM.
use super::{Beat, CSR_ACTIVE, CSR_DONE, CSR_START, descriptor};
use crate::registers::Registers;
use e200::Width;

/// [ASSUMPTION DMA-06] Eight ordered word reads, followed by a single
/// replacement of the local TCD. A failed read discards the staged copy.
/// PXD10RM describes a 32-byte reload without full bus-cycle timing.
#[derive(Clone)]
pub(super) struct Reload {
    pub channel: u8,
    pub link: Option<u8>,
    from: u32,
    index: usize,
    words: [u32; 8],
}
impl Reload {
    pub fn new(channel: u8, from: u32, link: Option<u8>) -> Self {
        debug_assert!(from.is_multiple_of(32));
        Self {
            channel,
            link,
            from,
            index: 0,
            words: [0; 8],
        }
    }
    pub fn beat(&self) -> Option<Beat> {
        if self.index == 8 {
            return None;
        }
        Some(Beat::Read {
            address: self.from + 4 * self.index as u32,
            width: Width::Word,
        })
    }
    pub fn accept(&mut self, value: u32) {
        self.words[self.index] = value;
        self.index += 1;
    }
    pub fn install(&self, r: &mut Registers, pending: bool) -> bool {
        debug_assert_eq!(self.index, 8);
        let address = descriptor(self.channel);
        for (word, &value) in self.words[..7].iter().enumerate() {
            r.put(address + word as u32 * 4, value);
        }
        // The retiring major loop owns DONE and ACTIVE. A START from
        // either the new descriptor or a concurrent request is eligible
        // for normal arbitration once the local copy is complete.
        let mut last = (self.words[7] & !CSR_ACTIVE) | CSR_DONE;
        if pending {
            last |= CSR_START
        }
        r.put(address + 28, last);
        last & CSR_START != 0
    }
}
