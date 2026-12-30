//! Memory-mapped reads. PXD10RM 30.4.4.2, 30.5.3.3 and 30.6.7.
//! This buffer keeps address tags. The immutable serial device supplies
//! the same bytes to the CPU, eDMA and passive display providers.
use super::{BASE, COMPLETE, FLAGS, STATUS, Transfer};
use crate::registers::Registers;
use e200::FaultKind;
const CONTROL: u32 = BASE + 0x158;
const BUSY: u32 = 5; // AHB_ACC and BUSY
const FULL: u32 = 1 << 11;
const NONEMPTY: u32 = 1 << 8;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Master {
    Cpu,
    Dma,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MasterActivity {
    pub reads: u64,
    pub waits: u64,
    pub ticks: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    pub cpu: MasterActivity,
    pub dma: MasterActivity,
    pub bursts: u64,
    pub completed: u64,
    pub replaced: u64,
    pub hits: u64,
    pub words: u64,
    pub pending: u16,
    pub available: u16,
}

#[derive(Clone, Default)]
pub(crate) struct Aperture {
    start: u32,
    loaded: u16,
    transfer: Option<Transfer>,
    // [ASSUMPTION QSPI-05] A master waits for one aligned word.
    // A completed response stays latched until consumed, even if
    // another request redirects the following speculative burst.
    waiting: [Option<u32>; 2],
    delivered: [Option<u32>; 2],
    stats: Activity,
    since: [Option<u64>; 2],
}
impl Aperture {
    pub fn record(&mut self, master: Master, now: u64, issue: Result<(), FaultKind>) {
        let count = match master {
            Master::Cpu => &mut self.stats.cpu,
            Master::Dma => &mut self.stats.dma,
        };
        let since = &mut self.since[master as usize];
        match issue {
            Err(FaultKind::WaitState) => {
                if since.is_none() {
                    *since = Some(now);
                    count.waits += 1
                }
            }
            outcome => {
                if let Some(start) = since.take() {
                    count.ticks += now.saturating_sub(start)
                }
                if outcome.is_ok() {
                    count.reads += 1
                }
            }
        }
    }
    pub fn invalidate(&mut self) {
        if self.active() {
            self.stats.replaced += 1
        }
        *self = Self {
            stats: self.stats,
            ..Default::default()
        };
    }
    pub fn active(&self) -> bool {
        self.transfer.is_some()
    }
    pub fn due(&self) -> u64 {
        self.transfer.map_or(super::NEVER, Transfer::due)
    }
    pub fn stats(&self) -> Activity {
        Activity {
            available: self.loaded,
            pending: self.transfer.map_or(0, |v| v.remaining),
            ..self.stats
        }
    }
    pub fn reset(&mut self, r: &mut Registers) {
        self.invalidate();
        r.put(STATUS, r.word(STATUS) & !(NONEMPTY | FULL));
    }
    pub fn held(&self, master: Master) -> bool {
        self.delivered[master as usize].is_none() && self.waiting.iter().any(Option::is_some)
    }
    pub fn read(
        &mut self,
        r: &mut Registers,
        master: Master,
        address: u32,
        now: u64,
        hz: u32,
        quad: bool,
    ) -> Result<(), FaultKind> {
        let port = master as usize;
        let word = address & 0x00ff_fffc;
        if self.delivered[port].take() == Some(word) {
            return Ok(());
        }
        let offset = word.wrapping_sub(self.start);
        if offset < u32::from(self.loaded) {
            self.stats.hits += 1;
            return Ok(());
        }
        if self
            .transfer
            .is_some_and(|t| offset < u32::from(self.loaded + t.remaining))
        {
            // This word will arrive on the current transfer.
            self.waiting[port] = Some(word);
        } else if !self.waiting.iter().any(Option::is_some) {
            // No other master's requested word remains outstanding.
            // A new address cancels the unused tail of the old burst.
            let control = r.word(CONTROL);
            let count = (control >> 10) & 31;
            let opcode = control & 0xff;
            if !(1..=16).contains(&count) || !matches!(opcode, 3 | 0x0b | 0x3b | 0xbb | 0x6b | 0xeb)
            {
                return Err(FaultKind::UnsupportedRegister);
            }
            let bytes = count * 4;
            let icr = (bytes << 16) | opcode;
            let t = Transfer::read(icr, word, quad, now, hz, r.word(BASE + 0x108) & 1 != 0)
                .ok_or(FaultKind::UnsupportedRegister)?;
            if self.active() {
                self.stats.replaced += 1;
                r.put(FLAGS, r.word(FLAGS) | COMPLETE)
            }
            self.stats.bursts += 1;
            self.start = word;
            self.loaded = 0;
            self.transfer = Some(t);
            self.waiting[port] = Some(word);
            r.put(STATUS, (r.word(STATUS) & !(FULL | NONEMPTY)) | BUSY);
        }
        Err(FaultKind::WaitState)
    }
    pub fn advance(&mut self, r: &mut Registers, now: u64) {
        while let Some(mut t) = self.transfer
            && t.due() <= now
            && t.due() != super::NEVER
        {
            let addr = self.start + u32::from(self.loaded);
            for (wait, reply) in self.waiting.iter_mut().zip(&mut self.delivered) {
                if *wait == Some(addr) {
                    *reply = wait.take()
                }
            }
            self.loaded += 4;
            self.stats.words += 1;
            t.advance(4);
            let mut status = r.word(STATUS) | NONEMPTY;
            if self.loaded == 64 {
                status |= FULL
            }
            if t.remaining == 0 {
                status &= !BUSY;
                self.transfer = None;
                self.stats.completed += 1;
                r.put(FLAGS, r.word(FLAGS) | COMPLETE)
            } else {
                self.transfer = Some(t)
            }
            r.put(STATUS, status)
        }
    }
}
