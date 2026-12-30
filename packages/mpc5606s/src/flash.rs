//! Three independent flash user arrays, PXD10RM chapter 17.
//! CFlash 0 and CFlash 1 share an address space and a bus interface
//! configuration. Only the modifying array can hold a read.
pub(super) mod layout;
pub(super) mod sequencer;
pub(super) mod timing;
use crate::registers::Registers;
use e200::{FaultKind, Width};
use layout::{Bank, CODE_SIZE, DATA_SIZE};
use sequencer::{Phase, Sequencer};
use std::sync::{Arc, OnceLock};

const FLASH0: u32 = 0xc3f8_8000;
const FLASH1: u32 = 0xc3fb_0000;
const CLEARABLE: u32 = 0x8000_c000;

pub(crate) fn initialize(r: &mut Registers) {
    timing::initialize(r);
    for bank in Bank::ALL {
        sequencer::initialize(r, bank);
    }
}

/// The two bus interface registers on bank 0 select the two
/// timing configurations. AIPS0 also mirrors the original block.
pub(crate) fn timing_register(a: u32) -> Option<u32> {
    match a {
        0xc3f8801c | 0xffe8801c => Some(FLASH0 + 0x1c),
        0xc3f88020 | 0xffe88020 => Some(FLASH0 + 0x20),
        _ => None,
    }
}

/// Copies share bytes with their original until a controller commits.
/// Recreating the peripheral block on reset never fills another MiB.
#[derive(Clone)]
pub(super) struct Flash {
    pub code: Arc<[u8]>,
    pub data: Arc<[u8]>,
    pub banks: [Sequencer; 3],
    pub active: Option<Bank>,
    pub invalidate: u8,
}

impl Default for Flash {
    fn default() -> Self {
        static EMPTY_CODE: OnceLock<Arc<[u8]>> = OnceLock::new();
        static EMPTY_DATA: OnceLock<Arc<[u8]>> = OnceLock::new();
        Self {
            code: EMPTY_CODE
                .get_or_init(|| vec![0xff; CODE_SIZE].into())
                .clone(),
            data: EMPTY_DATA
                .get_or_init(|| vec![0xff; DATA_SIZE].into())
                .clone(),
            banks: Bank::ALL.map(Sequencer::new),
            active: None,
            invalidate: 0,
        }
    }
}

impl Flash {
    #[inline]
    pub fn due(&self) -> u64 {
        self.active
            .map_or(u64::MAX, |bank| self.banks[bank as usize].due)
    }
    pub fn busy(&self) -> bool {
        self.due() != u64::MAX
    }
    pub fn reset(&mut self) {
        for bank in &mut self.banks {
            bank.reset()
        }
        self.active = None;
        self.invalidate = 0;
    }
    pub fn peek(&self, bank: Bank, a: u32, width: Width) -> Option<u32> {
        let image = if bank == Bank::Data {
            &self.data
        } else {
            &self.code
        };
        let start = bank.offset(a);
        let src = image.get(start..start + width as usize)?;
        let mut out = [0; 4];
        out[4 - src.len()..].copy_from_slice(src);
        Some(u32::from_be_bytes(out))
    }

    pub fn write(
        &mut self,
        bank: Bank,
        r: &mut Registers,
        a: u32,
        v: u32,
        now: u64,
    ) -> Result<(), FaultKind> {
        let seq = &mut self.banks[bank as usize];
        if self.active.is_some_and(|other| other != bank) && seq.starts_operation(a, v) {
            // [UNIMPLEMENTED FLASH-03] PXD10RM 17.2.7.1 forbids a
            // second simultaneous modify. Its response is unspecified.
            // Report a model gap before changing either command.
            return Err(FaultKind::UnsupportedRegister);
        }
        let was_busy = seq.busy();
        seq.write(r, a, v, now);
        if !was_busy && seq.busy() {
            // PXD10RM 17.4.4.8.4 and 17.4.4.9. The falling DONE edge
            // discards the affected bank's demand tags, including on
            // erase resume and commands initiated by another master.
            self.invalidate |= 1 << (bank as u8);
            self.active = Some(bank)
        }
        Ok(())
    }
    pub fn advance(&mut self, r: &mut Registers, now: u64) {
        let Some(bank) = self.active else { return };
        let image = if bank == Bank::Data {
            &mut self.data
        } else {
            &mut self.code
        };
        let seq = &mut self.banks[bank as usize];
        seq.advance(r, image, now);
        if seq.phase == Phase::Idle {
            self.active = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_clear_does_not_overwrite_array_configuration() {
        let mut r = Registers::cold();
        let mut flash = Flash::default();
        for bank in Bank::ALL {
            let base = bank.control();
            let reset = bank.idle_status();
            assert_eq!(r.word(base), reset);
            r.put(base, reset | CLEARABLE);
            flash.write(bank, &mut r, base, 0x80008000, 0).unwrap();
            assert_eq!(r.word(base), reset | 0x4000);
            // An EHV edge without an interlock cannot start a command.
            flash.write(bank, &mut r, base, 1, 0).unwrap();
            assert_eq!(r.word(base), reset | 0x4000);
            assert_eq!(flash.active, None);
        }
    }
}
