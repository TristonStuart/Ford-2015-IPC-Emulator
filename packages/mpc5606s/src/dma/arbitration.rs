//! Fixed and round-robin arbitration, PXD10RM sections 15.2.1.17 and
//! 15.4.3. The selected device has one group of sixteen channels.
use super::{CSR_DONE, Engine, Job, PRIORITY, descriptor};
use crate::{
    interrupts::Interrupts,
    registers::{DMA, Registers},
};
use e200::Width;

const ROUND_ROBIN: u32 = 4;
const HALT: u32 = 32;
const ECP: u32 = 128;
const DPA: u32 = 64;
const PRIORITY_ERROR: u32 = 1 << 14;

fn config(r: &Registers, n: u8) -> u32 {
    r.read(PRIORITY + u32::from(n), Width::Byte)
}
fn fixed(r: &Registers, mask: u32, preempt: bool) -> Option<u8> {
    let mut best = None;
    let mut priority = 0;
    for n in 0..16u8 {
        if mask & (1 << n) == 0 {
            continue;
        }
        let ctl = config(r, n);
        if preempt && ctl & DPA != 0 {
            continue;
        }
        // A fixed-priority tie also raises CPE at activation.
        if best.is_none() || ctl & 15 > priority {
            priority = ctl & 15;
            best = Some(n)
        }
    }
    best
}
fn unique(r: &Registers) -> bool {
    let mut seen = 0u16;
    for n in 0..16 {
        seen |= 1 << (config(r, n) & 15)
    }
    seen == u16::MAX
}
impl Engine {
    pub(super) fn select(&self, r: &Registers) -> Option<u8> {
        let mask = self.requests(r);
        if mask == 0 || r.word(DMA) & HALT != 0 {
            return None;
        }
        if r.word(DMA) & ROUND_ROBIN != 0 {
            (1..=16)
                .map(|offset| (self.previous + offset) & 15)
                .find(|n| mask & (1 << n) != 0)
        } else {
            fixed(r, mask, false)
        }
    }
    pub(super) fn preemptor(&self, r: &Registers, job: &Job) -> Option<u8> {
        // [MODEL DMA-08] Allow one suspended minor loop. Never split
        // a mixed-width read/write group. A resumed channel gets at
        // least one complete group before it can yield again.
        if self.suspended.is_some()
            || self.resumed
            || !job.can_preempt()
            || r.word(DMA) & (HALT | ROUND_ROBIN | 8) != 0
        {
            return None;
        }
        let current = config(r, job.channel);
        if current & ECP == 0 {
            return None;
        }
        let next = fixed(r, self.requests(r), true)?;
        (config(r, next) & 15 > current & 15).then_some(next)
    }
    pub(super) fn activate(&mut self, r: &mut Registers, irq: &mut Interrupts, ch: u8, at: u64) {
        self.pending &= !(1 << ch);
        self.previous = ch;
        if r.word(DMA) & ROUND_ROBIN == 0 && !unique(r) {
            self.fail(r, irq, ch, PRIORITY_ERROR, at);
            return;
        }
        match Job::load(r, ch) {
            Ok(job) => {
                self.accept_trigger(r, ch);
                r.set(descriptor(ch) + 30, Width::Half, job.csr & !CSR_DONE);
                self.next = at.saturating_add(4);
                self.job = Some(job);
            }
            Err(error) => self.fail(r, irq, ch, error, at),
        }
    }
}
