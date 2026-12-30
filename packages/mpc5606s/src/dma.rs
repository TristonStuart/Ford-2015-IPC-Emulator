//! eDMA engine and request mux. PXD10RM chapters 13 and 15.
//! The CPU schedules requests. The board services bus beats in time order.
mod descriptor;
use crate::{
    interrupts::Interrupts,
    registers::{DMA, Registers, TCD},
};
use descriptor::{Job, iterations};
use e200::{Access, BusFault, FaultKind, Width};
const MUX: u32 = 0xfffdc000;
const PRIORITY: u32 = DMA + 0x100;
const ES: u32 = DMA + 4;
const ERQ: u32 = DMA + 12;
const EEI: u32 = DMA + 20;
const INT: u32 = DMA + 36;
const ERR: u32 = DMA + 44;
const HRS: u32 = DMA + 52;
const CSR_START: u32 = 1;
const CSR_ACTIVE: u32 = 64;
const CANCEL: u32 = 1 << 17;
const ERROR_CANCEL: u32 = 1 << 16;
const CSR_DONE: u32 = 128;
const NEVER: u64 = u64::MAX;
fn descriptor(ch: u8) -> u32 {
    TCD + 32 * u32::from(ch)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beat {
    Read {
        address: u32,
        width: Width,
    },
    Write {
        address: u32,
        width: Width,
        value: u32,
    },
}
impl Beat {
    fn cost(self) -> u64 {
        // [ASSUMPTION DMA-02] One system cycle per memory data phase,
        // with two additional cycles on peripheral reads, three on writes.
        match self {
            Self::Read { address, .. } if crate::Peripherals::mapped(address) => 3,
            Self::Write { address, .. } if crate::Peripherals::mapped(address) => 4,
            _ => 1,
        }
    }
}
#[derive(Clone)]
pub(super) struct Engine {
    job: Option<Job>,
    pending: u32,
    previous: u8,
    lines: u64,
    mux_clock: bool,
    pub next: u64,
    pub completed: u64,
}
impl Default for Engine {
    fn default() -> Self {
        Self {
            job: None,
            pending: 0,
            previous: 15,
            lines: 0xff00_0000_0000_0000,
            mux_clock: false,
            next: NEVER,
            completed: 0,
        }
    }
}
pub(super) fn initialize(r: &mut Registers) {
    r.put(DMA, 0xe400);
    for n in 0..16 {
        r.set(PRIORITY + n, Width::Byte, n);
    }
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    if (a & 3) + w as u32 > 4 {
        return false;
    }
    if (TCD..TCD + 512).contains(&a)
        || (MUX..MUX + 16).contains(&a)
        || (PRIORITY..PRIORITY + 16).contains(&a)
    {
        return true;
    }
    if !(DMA..DMA + 56).contains(&a) {
        return false;
    }
    matches!(a-DMA,0..=7|12..=15|20..=31|36..=39|44..=47|52..=55)
}
impl Engine {
    fn requests(&self, r: &Registers) -> u32 {
        (self.pending | (r.word(ERQ) & r.word(HRS))) & !r.word(ERR) & 65535
    }
    fn schedule(&mut self, r: &Registers, now: u64) {
        if self.job.is_some() {
            return;
        }
        if r.word(DMA) & 32 != 0 || self.requests(r) == 0 {
            self.next = NEVER;
        } else {
            self.next = self.next.min(now.saturating_add(2));
        }
    }
    pub fn request_line(&mut self, r: &mut Registers, source: u8, high: bool, now: u64) {
        let bit = 1u64 << source;
        if high == (self.lines & bit != 0) {
            return;
        }
        self.lines ^= bit;
        self.refresh(r, now);
    }
    pub(super) fn set_mux_clock(&mut self, r: &mut Registers, running: bool, now: u64) {
        if self.mux_clock != running {
            self.mux_clock = running;
            self.refresh(r, now)
        }
    }
    fn refresh(&mut self, r: &mut Registers, now: u64) {
        let mut value = 0;
        for n in 0..16 {
            let mux = r.read(MUX + n, Width::Byte);
            if self.mux_clock && mux & 0xc0 == 0x80 && self.lines & (1 << (mux & 63)) != 0 {
                value |= 1 << n;
            }
        }
        r.put(HRS, value);
        self.schedule(r, now);
    }
    fn software(&mut self, r: &mut Registers, ch: u8) {
        self.pending |= 1u32 << ch;
        let a = descriptor(ch) + 30;
        r.set(a, Width::Half, r.half(a) | CSR_START);
    }
    fn select(&self, r: &Registers) -> Option<u8> {
        let mask = self.requests(r);
        if mask == 0 || r.word(DMA) & 32 != 0 {
            return None;
        }
        if r.word(DMA) & 4 != 0 {
            (1..=16)
                .map(|offset| (self.previous + offset) & 15)
                .find(|n| mask & (1 << n) != 0)
        } else {
            (0..16u8)
                .filter(|n| mask & (1 << n) != 0)
                .max_by_key(|&n| r.read(PRIORITY + u32::from(n), Width::Byte) & 15)
        }
    }
    fn error_irq(r: &mut Registers, irq: &mut Interrupts) {
        let err = r.word(ERR);
        if err == 0 {
            r.put(ES, r.word(ES) & 0x7fff_ffff);
        }
        if err & r.word(EEI) != 0 {
            irq.raise(10)
        } else {
            irq.clear(10)
        }
    }
    fn fail(&mut self, r: &mut Registers, irq: &mut Interrupts, ch: u8, error: u32, at: u64) {
        self.job = None;
        r.put(DMA, r.word(DMA) & !(CANCEL | ERROR_CANCEL));
        self.pending &= !(1 << ch);
        let a = descriptor(ch) + 30;
        r.set(a, Width::Half, r.half(a) & !(CSR_START | CSR_ACTIVE));
        r.put(ERR, r.word(ERR) | (1 << ch));
        r.put(ES, 0x80000000 | u32::from(ch) << 8 | error);
        if r.word(DMA) & 0x10 != 0 {
            r.put(DMA, r.word(DMA) | 0x20);
        }
        Self::error_irq(r, irq);
        self.next = NEVER;
        self.schedule(r, at);
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) -> bool {
        if a >= MUX {
            // [UNIMPLEMENTED DMA-03] Triggered mux inputs and unsupported
            // devices are explicit coverage gaps, not free-running requests.
            let bytes = &v.to_be_bytes()[4 - w as usize..];
            if bytes
                .iter()
                .any(|x| x & 128 != 0 && (x & 64 != 0 || !matches!(x&63,0..=14|56..=63)))
            {
                return false;
            }
            r.set(a, w, v);
            self.refresh(r, now);
            return true;
        }
        if a >= TCD {
            let ch = ((a - TCD) / 32) as u8;
            let csr = descriptor(ch) + 30;
            if a + w as u32 > csr {
                let before = r.read(a, w);
                let old = r.half(csr);
                r.set(a, w, v);
                let cfg =
                    (r.half(csr) & !(CSR_ACTIVE | CSR_DONE)) | (old & (CSR_ACTIVE | CSR_DONE));
                if cfg & 16 != 0 {
                    r.set(a, w, before);
                    return false;
                }
                r.set(csr, Width::Half, cfg);
                if cfg & CSR_START != 0 {
                    self.software(r, ch);
                } else {
                    self.pending &= !(1 << ch);
                }
            } else {
                r.set(a, w, v);
            }
        } else if a >= PRIORITY {
            r.set(a, w, v & 0xcfcf_cfcf);
        } else if (DMA + 24..DMA + 32).contains(&a) {
            for j in 0..w as u32 {
                let cmd = (v >> (8 * (w as u32 - j - 1))) as u8;
                if cmd & 0x80 != 0 {
                    continue;
                }
                let mask = if cmd & 64 != 0 {
                    65535
                } else {
                    1u32 << (cmd & 15)
                };
                let update = |r: &mut Registers, addr: u32, on: bool| {
                    r.put(
                        addr,
                        if on {
                            r.word(addr) | mask
                        } else {
                            r.word(addr) & !mask
                        },
                    )
                };
                match a + j - DMA {
                    24 => update(r, ERQ, true),
                    25 => update(r, ERQ, false),
                    26 => update(r, EEI, true),
                    27 => update(r, EEI, false),
                    28 => {
                        update(r, INT, false);
                        for i in 0..16 {
                            if mask & (1 << i) != 0 {
                                irq.clear(11 + i);
                            }
                        }
                    }
                    29 => update(r, ERR, false),
                    30 => {
                        for i in 0..16 {
                            if mask & (1 << i) != 0 {
                                self.software(r, i);
                            }
                        }
                    }
                    31 => {
                        for i in 0..16 {
                            if mask & (1 << i) != 0 {
                                let t = descriptor(i) + 30;
                                r.set(t, Width::Half, r.half(t) & !CSR_DONE);
                            }
                        }
                    }
                    _ => unreachable!(),
                }
            }
            Self::error_irq(r, irq);
        } else {
            let p = a & !3;
            match p {
                DMA => {
                    // Table 15-2. The request is self-clearing. An idle
                    // engine has no unfinished sequence to cancel.
                    let old = r.word(p);
                    r.set(a, w, v);
                    let control = r.word(p);
                    let request = if self.job.is_some() {
                        (old | control) & (CANCEL | ERROR_CANCEL)
                    } else {
                        0
                    };
                    r.put(DMA, control & 0xffff | request);
                }
                ERQ | EEI => {
                    r.set(a, w, v);
                    r.put(p, r.word(p) & 65535);
                    Self::error_irq(r, irq);
                }
                ES | INT | ERR | HRS => {}
                _ => return false,
            }
        }
        self.schedule(r, now);
        true
    }
    fn finish(&mut self, r: &mut Registers, irq: &mut Interrupts, at: u64) {
        let mut job = self.job.take().unwrap();
        let ch = job.channel;
        let last = iterations(job.citer) == 1;
        let half = iterations(job.citer) - 1 == iterations(job.biter) / 2;
        let ptr = descriptor(ch) + 30;
        job.update(r, last);
        let mut csr = (r.half(ptr) & !(CSR_ACTIVE | CSR_DONE | CSR_START))
            | if self.pending & (1 << ch) != 0 {
                CSR_START
            } else {
                0
            };
        if last {
            self.completed += 1;
            csr |= CSR_DONE;
            if job.csr & 8 != 0 {
                r.put(ERQ, r.word(ERQ) & !(1 << ch));
            }
        }
        r.set(ptr, Width::Half, csr);
        if last && job.csr & 2 != 0 || !last && half && job.csr & 4 != 0 {
            r.put(INT, r.word(INT) | (1 << ch));
            irq.raise(11 + u16::from(ch));
        }
        if last && job.csr & 32 != 0 {
            self.software(r, ((job.csr >> 8) & 15) as u8);
        }
        if !last && job.citer & 0x8000 != 0 {
            self.software(r, ((job.citer >> 9) & 15) as u8);
        }
        self.next = NEVER;
        self.schedule(r, at);
    }
    pub fn poll(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) -> Option<Beat> {
        while self.next <= now && self.next != NEVER {
            let at = self.next;
            if let Some(job) = &self.job {
                let cancel = r.word(DMA) & (CANCEL | ERROR_CANCEL);
                // [MODEL DMA-05] Finish the staged operand group before
                // cancelling. Do not discard part of a mixed-width operand.
                if cancel != 0 && job.between_groups() {
                    r.put(DMA, r.word(DMA) & !(CANCEL | ERROR_CANCEL));
                    if cancel & ERROR_CANCEL != 0 {
                        self.fail(r, irq, job.channel, ERROR_CANCEL, at);
                    } else {
                        self.finish(r, irq, at);
                    }
                    continue;
                }
                if let Some(beat) = job.beat() {
                    return Some(beat);
                }
                self.finish(r, irq, at);
            } else if let Some(ch) = self.select(r) {
                self.pending &= !(1 << ch);
                self.previous = ch;
                match Job::load(r, ch) {
                    Ok(job) => {
                        r.set(descriptor(ch) + 30, Width::Half, job.csr & !CSR_DONE);
                        self.next = at.saturating_add(4);
                        self.job = Some(job);
                    }
                    Err(error) => self.fail(r, irq, ch, error, at),
                }
            } else {
                self.next = NEVER;
            }
        }
        None
    }
    pub fn complete(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        result: Result<u32, BusFault>,
    ) -> Result<(), BusFault> {
        let invalid = || BusFault {
            address: DMA,
            width: Width::Word,
            access: Access::Read,
            kind: FaultKind::UnsupportedDma,
        };
        let job = self.job.as_mut().ok_or_else(invalid)?;
        let beat = job.beat().ok_or_else(invalid)?;
        match result {
            Ok(value) => {
                job.complete(beat, value);
                let mut delay = beat.cost();
                if job.beat().is_none() {
                    delay += 3;
                } else if matches!(beat, Beat::Write { .. }) {
                    delay += match job.csr >> 14 {
                        2 => 4,
                        3 => 8,
                        _ => 0,
                    };
                }
                self.next = self.next.saturating_add(delay);
            }
            Err(fault) if matches!(fault.kind, FaultKind::Unmapped | FaultKind::TransferError) => {
                let ch = job.channel;
                self.fail(
                    r,
                    irq,
                    ch,
                    if matches!(beat, Beat::Read { .. }) {
                        2
                    } else {
                        1
                    },
                    self.next,
                );
            }
            Err(fault) => return Err(fault),
        }
        Ok(())
    }
}
