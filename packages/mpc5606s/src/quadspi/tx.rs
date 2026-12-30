//! Serial-mode transmit FIFO and command transport. PXD10RM 30.5.3.2,
//! 30.5.3.6 and 30.7.1. The external device owns cell timing.
use super::{BASE, FLAGS, NEVER, REFERENCE_HZ, STATUS};
use crate::registers::Registers;
use serial_nor::{Device, Erase, Page};
use std::collections::VecDeque;

const TBSR: u32 = BASE + 0x150;
const TX_FULL: u32 = 1 << 27;
const TX_NONEMPTY: u32 = 1 << 24;
const FILL: u32 = 1 << 27;
const UNDERRUN: u32 = 1 << 26;
const DEPTH: usize = 15;

#[derive(Clone, Default)]
pub(super) struct Buffer {
    words: VecDeque<u32>,
    supplied: u16,
    halted: bool,
}
impl Buffer {
    pub fn clear(&mut self, r: &mut Registers) {
        self.words.clear();
        self.supplied = 0;
        self.halted = false;
        self.update(r);
    }
    pub fn push(&mut self, r: &mut Registers, word: u32) -> bool {
        if self.words.len() == DEPTH || self.halted {
            return false;
        }
        self.words.push_back(word);
        self.supplied = (self.supplied + 4) & 511;
        self.update(r);
        true
    }
    fn pull(&mut self, r: &mut Registers) -> Option<u32> {
        let result = self.words.pop_front();
        if result.is_none() {
            self.halted = true;
            r.put(FLAGS, r.word(FLAGS) | UNDERRUN)
        }
        self.update(r);
        result
    }
    pub fn update(&self, r: &mut Registers) {
        let full = self.words.len() == DEPTH;
        let mut status = r.word(STATUS) & !(TX_FULL | TX_NONEMPTY);
        if full {
            status |= TX_FULL
        }
        if !self.words.is_empty() {
            status |= TX_NONEMPTY
        }
        let mut flags = r.word(FLAGS) & !FILL;
        if !self.halted && !full {
            flags |= FILL
        }
        r.put(FLAGS, flags);
        r.put(STATUS, status);
        r.put(
            TBSR,
            (u32::from(self.supplied) << 16) | ((self.words.len() as u32 * 4) << 8),
        );
    }
    pub fn bytes(&self) -> u8 {
        self.words.len() as u8 * 4
    }
}

#[derive(Clone)]
enum Action {
    Latch(bool),
    Erase(Erase, u32),
    Program(Page),
}
#[derive(Clone)]
pub(super) struct Send {
    action: Action,
    start: u64,
    clock: u32,
    clocks: u64,
    width: u8,
    pub remaining: u16,
    ignored: bool,
}
pub(super) enum Result {
    More,
    Finished,
    Starved,
}
impl Send {
    pub fn new(
        icr: u32,
        address: u32,
        quad: bool,
        start: u64,
        hz: u32,
        was_busy: bool,
    ) -> Option<Self> {
        let size = (icr >> 16) as u16;
        let op = icr as u8;
        let (action, clocks, remaining) = match op {
            0x06 | 0x04 => (Action::Latch(op == 6), 8, 0),
            0x02 | 0x32 if size > 0 && (op == 2 || quad) => {
                (Action::Program(Page::new(address)), 32, size)
            }
            0x20 => (Action::Erase(Erase::Sector, address), 32, 0),
            0x52 => (Action::Erase(Erase::Block32, address), 32, 0),
            0xd8 => (Action::Erase(Erase::Block64, address), 32, 0),
            0xc7 | 0x60 => (Action::Erase(Erase::Chip, 0), 8, 0),
            _ => return None,
        };
        Some(Self {
            action,
            start,
            clock: hz,
            clocks,
            width: if op == 0x32 { 2 } else { 8 },
            remaining,
            ignored: was_busy,
        })
    }
    pub fn due(&self) -> u64 {
        if self.clock == 0 {
            return NEVER;
        }
        self.start
            .saturating_add((self.clocks * REFERENCE_HZ).div_ceil(u64::from(self.clock)))
    }
    /// [ASSUMPTION NOR-03] Pull a complete word at the start of its
    /// data clocks, after the header. An underrun abandons the staged
    /// page. A short tail consumes the high lanes of its final word.
    pub fn edge(
        &mut self,
        r: &mut Registers,
        fifo: &mut Buffer,
        chip: &mut Device,
        now: u64,
    ) -> Result {
        if self.remaining > 0 {
            let Some(word) = fifo.pull(r) else {
                return Result::Starved;
            };
            let n = self.remaining.min(4);
            if let Action::Program(page) = &mut self.action {
                page.push(&word.to_be_bytes()[..n as usize])
            }
            self.remaining -= n;
            self.clocks += u64::from(n) * u64::from(self.width);
            return Result::More;
        }
        if self.ignored {
            chip.count_ignored();
        } else {
            match &self.action {
                Action::Latch(enable) => chip.write_enable(*enable),
                Action::Erase(kind, address) => chip.erase(now, *address, *kind),
                Action::Program(page) => chip.program(now, page.clone()),
            };
        }
        Result::Finished
    }
}
