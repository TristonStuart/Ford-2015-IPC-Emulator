//! Two DSPI controllers and the conventional SPI registers of QuadSPI.
//! PXD10RM chapters 11 and 30. Times are in peripheral-set 2 source cycles.
use crate::{
    interrupts::Interrupts,
    registers::{CGM, Registers},
};
use e200::Width;
use std::collections::VecDeque;
const BASES: [u32; 3] = [0xfff90000, 0xfff94000, 0xfffa8000];
const VECTORS: [u16; 3] = [74, 94, 201];
const PRESCALE: [u64; 4] = [2, 3, 5, 7];
const BAUD: [u64; 16] = [
    2, 4, 6, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768,
];
const HALT: u32 = 1;
const DISABLED: u32 = 1 << 14;
const MASTER: u32 = 1 << 31;
const QMODE: u32 = 128;
const SR: u32 = 44;
const RSER: u32 = 48;
const TCF: u32 = 1 << 31;
const RUNNING: u32 = 1 << 30;
const EOQF: u32 = 1 << 28;
const TFUF: u32 = 1 << 27;
const TFFF: u32 = 1 << 25;
const RFOF: u32 = 1 << 19;
const RFDF: u32 = 1 << 17;
const FLAGS: u32 = TCF | EOQF | TFUF | TFFF | RFOF | RFDF;
const NEVER: u64 = u64::MAX;

pub(super) fn index(a: u32, w: Width) -> Option<usize> {
    let n = match a & !0x3fff {
        0xfff90000 => 0,
        0xfff94000 => 1,
        0xfffa8000 => 2,
        _ => return None,
    };
    let off = a & 0x3fff;
    let valid =
        matches!(off, 0 | 8 | 0x2c..=0x38) || (12..=if n == 2 { 16 } else { 40 }).contains(&off);
    (valid && off & 3 == 0 && w == Width::Word).then_some(n)
}
pub(super) fn initialize(r: &mut Registers) {
    for (i, b) in BASES.into_iter().enumerate() {
        r.put(b, 0x4001);
        r.put(b + SR, TFFF);
        for j in 0..if i == 2 { 2 } else { 8 } {
            r.put(b + 12 + 4 * j, 0x78000000);
        }
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub completed: u64,
    pub last_output: u16,
    pub last_select: u8,
}
#[derive(Clone)]
pub(super) struct Port {
    tx: VecDeque<u32>,
    rx: VecDeque<u16>,
    active: Option<u32>,
    pub due: u64,
    pub stats: Status,
    pub input: u16,
}
impl Default for Port {
    fn default() -> Self {
        Self {
            tx: VecDeque::new(),
            rx: VecDeque::new(),
            active: None,
            due: NEVER,
            stats: Status::default(),
            input: u16::MAX,
        }
    }
}
fn is_sfm(r: &Registers, n: usize) -> bool {
    n == 2 && r.word(BASES[n]) & QMODE != 0
}
fn ready(r: &Registers, n: usize) -> bool {
    r.word(BASES[n]) & (HALT | DISABLED | MASTER) == MASTER
        && !is_sfm(r, n)
        && r.word(BASES[n] + SR) & EOQF == 0
}
fn attr(r: &Registers, n: usize, word: u32) -> u32 {
    r.word(BASES[n] + 12 + 4 * ((word >> 28) & 7))
}
fn depth(r: &Registers, n: usize, receive: bool) -> usize {
    if r.word(BASES[n]) & (if receive { 1 << 12 } else { 1 << 13 }) != 0 {
        1
    } else if n == 2 {
        16
    } else {
        4
    }
}
impl Port {
    // [MODEL SPI-01] Shift an entire word in the calculated baud interval.
    // Chip select and inter-frame delays, CRC and slave mode are not timed.
    fn begin(&mut self, r: &Registers, n: usize, now: u64) {
        if self.active.is_some() || !ready(r, n) {
            return;
        }
        let dc = (r.word(CGM + 0x37c) >> 16) & 255;
        if dc & 128 == 0 {
            return;
        }
        if let Some(cmd) = self.tx.pop_front() {
            let cfg = attr(r, n, cmd);
            let bits = 1 + ((cfg >> 27) & 15);
            let ticks = PRESCALE[(cfg >> 16 & 3) as usize]
                * BAUD[(cfg & 15) as usize]
                * u64::from(1 + (dc & 15))
                * u64::from(bits);
            self.due = now.saturating_add(ticks.div_ceil(1 + u64::from(cfg >> 31)));
            self.active = Some(cmd);
        }
    }
    fn counters(&self, r: &mut Registers, n: usize) {
        let b = BASES[n];
        let flags = r.word(b + SR) & FLAGS;
        let running = if ready(r, n) { RUNNING } else { 0 };
        r.put(
            b + SR,
            flags
                | running
                | (self.tx.len().min(15) as u32) << 12
                | (self.rx.len().min(15) as u32) << 4,
        );
        r.put(b + 56, self.rx.front().copied().unwrap_or(0).into());
    }
    pub fn sync(&self, r: &Registers, irq: &mut Interrupts, n: usize) -> [bool; 2] {
        let b = BASES[n];
        if is_sfm(r, n) {
            return [false; 2];
        }
        let enable = r.word(b + RSER);
        let bits = r.word(b + SR) & enable;
        let dma_tx = enable & (TFFF >> 1) != 0;
        let dma_rx = enable & (RFDF >> 1) != 0;
        for (i, active) in [
            bits & (TFUF | RFOF) != 0,
            bits & EOQF != 0,
            bits & TFFF != 0 && !dma_tx,
            bits & TCF != 0,
            bits & RFDF != 0 && !dma_rx,
        ]
        .into_iter()
        .enumerate()
        {
            let v = VECTORS[n] + i as u16;
            if active { irq.raise(v) } else { irq.clear(v) }
        }
        [bits & TFFF != 0 && dma_tx, bits & RFDF != 0 && dma_rx]
    }
    pub fn pop(&mut self, r: &mut Registers, n: usize) -> u32 {
        let data = self.rx.pop_front().unwrap_or(0);
        self.counters(r, n);
        data.into()
    }
    pub fn write(&mut self, r: &mut Registers, n: usize, a: u32, v: u32, now: u64) -> bool {
        let b = BASES[n];
        match a - b {
            0 => {
                if n != 2 && v & 0x30000000 != 0 {
                    return false;
                }
                if v & 0x800 != 0 {
                    self.tx.clear();
                }
                if v & 0x400 != 0 {
                    self.rx.clear();
                }
                let mask = if n == 2 { 0xcfff_f3f9 } else { 0xcd3f_7301 };
                r.put(a, v & mask);
            }
            8 => r.put(a, v & 0xffff0000),
            12..=40 => r.put(a, v),
            SR => r.put(a, r.word(a) & !(v & FLAGS)),
            RSER => r.put(a, v & (FLAGS | TFFF >> 1 | RFDF >> 1)),
            52 => {
                if is_sfm(r, n) || r.word(b) & MASTER == 0 || n == 2 && v >> 28 & 7 > 1 {
                    return false;
                }
                if self.tx.len() < depth(r, n, false) {
                    self.tx.push_back(v);
                }
                if self.tx.len() >= depth(r, n, false) {
                    r.put(b + SR, r.word(b + SR) & !TFFF);
                }
            }
            _ => return false,
        }
        self.begin(r, n, now);
        self.counters(r, n);
        true
    }
    pub fn advance(&mut self, r: &mut Registers, n: usize, now: u64) {
        let b = BASES[n];
        while self.due <= now && self.due != NEVER {
            let at = self.due;
            self.due = NEVER;
            let cmd = self.active.take().unwrap();
            let bits = 1 + ((attr(r, n, cmd) >> 27) & 15);
            let mask = (1u32 << bits) - 1;
            let mut flags = TCF | TFFF;
            if cmd & 1 << 27 != 0 {
                flags |= EOQF;
            }
            let count = if cmd & 1 << 26 != 0 {
                0
            } else {
                r.word(b + 8) >> 16
            };
            r.put(b + 8, count.wrapping_add(1) << 16);
            self.stats.completed += 1;
            self.stats.last_output = (cmd & mask) as u16;
            self.stats.last_select = (cmd >> 16) as u8;
            if self.rx.len() == depth(r, n, true) {
                flags |= RFOF;
                if r.word(b) & (1 << 24) != 0 {
                    self.rx.pop_front();
                }
            }
            if self.rx.len() < depth(r, n, true) {
                self.rx.push_back(self.input & mask as u16);
                flags |= RFDF;
            }
            r.put(b + SR, r.word(b + SR) | flags);
            self.begin(r, n, at);
            self.counters(r, n);
        }
    }
}
