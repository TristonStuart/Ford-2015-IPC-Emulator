//! External x16 Microwire chip. No direct application-memory access.
use images::{CHIP_SIZE, Encoding};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub reads: u64,
    pub writes: u64,
    pub erases: u64,
}
/// [ASSUMPTION EEPROM-01] Until the board's chip has been identified,
/// assume the same 2 ms internal cycle for a word and the entire array.
pub const DEFAULT_CYCLE_US: u32 = 2000;

/// Pin-level trace of command acceptance and completion. No word values
/// are recorded. An all-chip operation has no individual word index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Read,
    WriteEnable,
    WriteDisable,
    Write,
    Erase,
    WriteAll,
    EraseAll,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Read,
    Latch,
    Start,
    Commit,
    Disabled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transaction {
    pub tick: u64,
    pub operation: Operation,
    pub phase: Phase,
    pub word: Option<u16>,
    pub changed: u16,
}
#[derive(Clone)]
struct Pending {
    at: u64,
    all: bool,
    erase: bool,
    index: usize,
    value: u16,
}

#[derive(Clone)]
pub struct Eeprom {
    bytes: [u8; CHIP_SIZE],
    selected: bool,
    clock: bool,
    enabled: bool,
    edges: u32,
    cmd: u16,
    index: usize,
    word: u16,
    out: bool,
    pending: Option<Pending>,
    cycle_us: u32,
    trace: Option<Vec<Transaction>>,
    pub counts: Activity,
}
impl Eeprom {
    pub fn new(input: Option<&[u8; CHIP_SIZE]>) -> Self {
        Self {
            bytes: input.copied().unwrap_or([0xff; CHIP_SIZE]),
            selected: false,
            clock: false,
            enabled: false,
            edges: 0,
            cmd: 0,
            index: 0,
            word: 0,
            out: true,
            pending: None,
            cycle_us: DEFAULT_CYCLE_US,
            trace: None,
            counts: Activity::default(),
        }
    }
    /// Applies to future operations only. Changing the assumed cycle
    /// never moves the deadline of an operation already in progress.
    pub fn set_cycle_us(&mut self, us: u32) {
        self.cycle_us = us
    }
    pub fn cycle_us(&self) -> u32 {
        self.cycle_us
    }
    pub fn set_tracing(&mut self, on: bool) {
        if on {
            self.trace.get_or_insert_with(Vec::new);
        } else {
            self.trace = None
        }
    }
    pub fn transactions(&self) -> Option<&[Transaction]> {
        self.trace.as_deref()
    }
    pub fn drain_transactions(&mut self) -> impl Iterator<Item = Transaction> + '_ {
        self.trace.iter_mut().flat_map(|v| v.drain(..))
    }
    fn record(
        &mut self,
        tick: u64,
        operation: Operation,
        phase: Phase,
        word: Option<u16>,
        changed: u16,
    ) {
        if let Some(events) = self.trace.as_mut() {
            events.push(Transaction {
                tick,
                operation,
                phase,
                word,
                changed,
            })
        }
    }
    /// Copy committed words only. No pin changes, busy polling or
    /// time advancement. A checkpoint also preserves the pending cycle.
    pub fn snapshot(&self, format: Encoding) -> [u8; CHIP_SIZE] {
        match format {
            Encoding::Physical => self.bytes,
            Encoding::Logical => self.bytes.map(|x| !x),
        }
    }
    pub fn busy_until(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.at)
    }
    pub fn data_out(&self) -> bool {
        self.out
    }
    pub fn advance(&mut self, now: u64) {
        if self.pending.as_ref().is_some_and(|p| now >= p.at) {
            let p = self.pending.take().unwrap();
            let bytes = p.value.to_be_bytes();
            let mut changed = 0;
            let words = self.bytes.as_chunks_mut::<2>().0;
            let range = if p.all {
                0..words.len()
            } else {
                p.index..p.index + 1
            };
            for pair in &mut words[range] {
                changed += u16::from(*pair != bytes);
                *pair = bytes;
            }
            self.record(p.at, p.operation(), Phase::Commit, p.address(), changed);
            if p.erase {
                self.counts.erases += 1
            } else {
                self.counts.writes += 1
            }
            self.out = true;
        }
    }
    pub fn select(&mut self, on: bool, now: u64) {
        self.advance(now);
        if on == self.selected {
            return;
        }
        if !on && self.pending.is_none() {
            self.finish(now)
        }
        self.selected = on;
        self.edges = 0;
        self.cmd = 0;
        self.word = 0;
        self.out = !on || self.pending.is_none();
    }
    fn read_word(&mut self, index: usize, now: u64) {
        self.index = index & 1023;
        let at = self.index * 2;
        self.word = u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]]);
        self.counts.reads += 1;
        self.record(
            now,
            Operation::Read,
            Phase::Read,
            Some(self.index as u16),
            0,
        );
    }
    pub fn clock(&mut self, level: bool, bit: bool, now: u64) {
        self.advance(now);
        let rising = level && !self.clock;
        self.clock = level;
        if !self.selected || !rising || self.pending.is_some() || (self.edges == 0 && !bit) {
            return;
        }
        self.edges = self.edges.saturating_add(1);
        if self.edges <= 13 {
            self.cmd = (self.cmd << 1) | u16::from(bit);
            if self.edges == 13 && self.op() == 2 {
                self.out = false;
                self.read_word(self.cmd as usize, now)
            }
        } else if self.op() == 2 {
            let pos = (self.edges - 14) % 16;
            if pos == 0 && self.edges > 14 {
                self.read_word(self.index + 1, now)
            }
            self.out = self.word & (1 << (15 - pos)) != 0;
        } else if self.edges <= 29 {
            self.word = (self.word << 1) | u16::from(bit)
        }
    }
    fn op(&self) -> u16 {
        self.cmd >> 10 & 3
    }
    fn finish(&mut self, now: u64) {
        let all = self.op() == 0;
        let ctl = self.cmd >> 8 & 3;
        if all && self.edges == 13 && matches!(ctl, 0 | 3) {
            self.enabled = ctl == 3;
            self.record(
                now,
                if self.enabled {
                    Operation::WriteEnable
                } else {
                    Operation::WriteDisable
                },
                Phase::Latch,
                None,
                0,
            );
            return;
        }
        let erase = self.op() == 3 || all && ctl == 2;
        let write = self.op() == 1 || all && ctl == 1;
        if !(erase && self.edges == 13 || write && self.edges == 29) {
            return;
        }
        let pending = Pending {
            at: now.saturating_add(u64::from(self.cycle_us) * (crate::REFERENCE_HZ / 1_000_000)),
            all,
            erase,
            index: self.cmd as usize & 1023,
            value: if erase { 0xffff } else { self.word },
        };
        let phase = if self.enabled {
            Phase::Start
        } else {
            Phase::Disabled
        };
        self.record(now, pending.operation(), phase, pending.address(), 0);
        if self.enabled {
            self.pending = Some(pending);
            if self.cycle_us == 0 {
                self.advance(now)
            }
        }
    }
}
impl Pending {
    fn address(&self) -> Option<u16> {
        (!self.all).then_some(self.index as u16)
    }
    fn operation(&self) -> Operation {
        match (self.all, self.erase) {
            (false, false) => Operation::Write,
            (false, true) => Operation::Erase,
            (true, false) => Operation::WriteAll,
            (true, true) => Operation::EraseAll,
        }
    }
}
