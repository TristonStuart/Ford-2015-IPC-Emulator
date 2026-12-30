//! External x16 Microwire chip. No direct application-memory access.
use images::{CHIP_SIZE, Encoding};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub reads: u64,
    pub writes: u64,
    pub erases: u64,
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
            counts: Activity::default(),
        }
    }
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
            if p.all {
                for pair in self.bytes.as_chunks_mut::<2>().0 {
                    pair.copy_from_slice(&bytes)
                }
            } else {
                self.bytes[p.index * 2..p.index * 2 + 2].copy_from_slice(&bytes)
            }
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
    fn read_word(&mut self, index: usize) {
        self.index = index & 1023;
        let at = self.index * 2;
        self.word = u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]]);
        self.counts.reads += 1;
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
                self.read_word(self.cmd as usize)
            }
        } else if self.op() == 2 {
            let pos = (self.edges - 14) % 16;
            if pos == 0 && self.edges > 14 {
                self.read_word(self.index + 1)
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
            return;
        }
        if !self.enabled {
            return;
        }
        let erase = self.op() == 3 || all && ctl == 2;
        let write = self.op() == 1 || all && ctl == 1;
        if !(erase && self.edges == 13 || write && self.edges == 29) {
            return;
        }
        // [ASSUMPTION EEPROM-01] Busy time is provisionally 2 ms for all operations.
        self.pending = Some(Pending {
            at: now + 2 * crate::CYCLES_PER_MS,
            all,
            erase,
            index: self.cmd as usize & 1023,
            value: if erase { 0xffff } else { self.word },
        });
    }
}
