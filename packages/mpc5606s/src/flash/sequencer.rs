//! Program and erase controller for one user array, PXD10RM
//! sections 17.2.7 and 17.3.7. All addresses on the bus are absolute.
//! A latch holds two words. Bytes live in the shared flash device.
use super::layout::Bank;
use crate::{REFERENCE_HZ, interrupts::Interrupts, registers::Registers};
use e200::{FaultKind, Width};
use std::sync::Arc;

const MCR: u32 = 0;
const LML: u32 = 4;
const HBL: u32 = 8;
const SLL: u32 = 12;
const LMS: u32 = 16;
const ADR: u32 = 24;
const PGM: u32 = 16;
const PSUS: u32 = 8;
const ERS: u32 = 4;
const ESUS: u32 = 2;
const EHV: u32 = 1;
const DONE: u32 = 0x400;
const PEG: u32 = 0x200;
const RWE: u32 = 0x4000;
const ENABLE: u32 = 1 << 31;
const NEVER: u64 = u64::MAX;
const US: u64 = REFERENCE_HZ / 1_000_000;

// [ASSUMPTION DFLASH-01] MPC5606S data sheet, flash characteristics.
// Nominal program and per-sector erase. Use the maximum suspend latency.
// Aborts take one reference tick until a hardware value is available.
const PROGRAM: u64 = 22 * US;
const SUSPEND: u64 = 30 * US;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Staged,
    Programming,
    Erasing,
    Suspending,
    Suspended,
    Aborting,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    pub programs: u64,
    pub erased_sectors: u64,
    pub protected: u64,
    pub failures: u64,
    pub interrupted: u64,
    pub suspends: u64,
    pub waits: u64,
    pub blocked_reads: u64,
    pub indeterminate_reads: u64,
    pub last_change: Option<u64>,
}
#[derive(Clone)]
pub(crate) struct Sequencer {
    bank: Bank,
    pub stats: Activity,
    pub phase: Phase,
    pub due: u64,
    address: Option<usize>,
    data: [u8; 8],
    remaining: u64,
}
pub(super) fn initialize(r: &mut Registers, bank: Bank) {
    let base = bank.control();
    r.put(base, bank.idle_status());
    // [ASSUMPTION DFLASH-02] The three user arrays exclude factory
    // settings. Start with both lock maps protected on every reset.
    r.put(base + LML, 0x0013_ffff);
    r.put(base + SLL, 0x0013_ffff);
    r.put(base + HBL, 0x3f);
}
impl Sequencer {
    pub fn new(bank: Bank) -> Self {
        Self {
            bank,
            stats: Activity::default(),
            phase: Phase::Idle,
            due: NEVER,
            address: None,
            data: [0xff; 8],
            remaining: 0,
        }
    }
    pub fn busy(&self) -> bool {
        self.due != NEVER
    }
    fn clear_stage(&mut self) {
        self.address = None;
        self.data = [0xff; 8];
        self.due = NEVER;
        self.phase = Phase::Idle;
    }
    pub fn reset(&mut self) {
        if self.busy() || self.phase == Phase::Suspended {
            self.stats.interrupted += 1;
        }
        self.clear_stage()
    }
    pub fn check_read(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        now: u64,
    ) -> Result<(), FaultKind> {
        if self.busy() {
            // [MODEL DFLASH-03] The read-while-write selectors in each PFCR
            // occupy nonadjacent bits 16, 15 and 7 in LSB numbering.
            // A bridge error never reaches the array's own RWE latch.
            let policy = super::timing::config(r)[usize::from(self.bank == Bank::Data)];
            if policy & 0x10000 == 0 {
                self.stats.blocked_reads += 1;
                return Err(FaultKind::TransferError);
            }
            if policy & 0x8000 == 0 && matches!(self.phase, Phase::Erasing | Phase::Programming) {
                self.abort(r, now);
            }
            // 110 and 100 request the sticky ECSM stall or abort
            // notification. The MSB-indexed figure places the final
            // field bit at bit 7 in the integer mask.
            if policy & 0x80 == 0 {
                crate::ecsm::notify_flash(r, irq, self.bank, policy & 0x8000 == 0)
            }
            self.stats.waits += 1;
            return Err(FaultKind::WaitState);
        }
        if self.phase == Phase::Suspended
            && self.selected(r) & self.bank.sector(self.bank.offset(a)) != 0
        {
            // [ASSUMPTION DFLASH-04] A targeted sector is electrically
            // indeterminate. Keep the last commit and count the read.
            self.stats.indeterminate_reads += 1;
        }
        Ok(())
    }
    /// [MODEL DFLASH-05] The first array write captures AD22:3.
    /// Following writes replace the lane selected by address bit 2.
    pub fn stage(&mut self, r: &Registers, a: u32, w: Width, value: u32) -> Result<(), FaultKind> {
        let status = r.word(self.bank.control());
        if Bank::for_address(a) != Some(self.bank)
            || w != Width::Word
            || a & 3 != 0
            || status & (ERS | PGM) == 0
            || status & (EHV | ESUS) != 0
            || status & DONE == 0
        {
            return Err(FaultKind::TransferError);
        }
        self.address.get_or_insert(self.bank.offset(a) & !7);
        if status & PGM != 0 {
            let lane = (a & 4) as usize;
            self.data[lane..lane + 4].copy_from_slice(&value.to_be_bytes());
        }
        self.phase = Phase::Staged;
        Ok(())
    }
    pub fn starts_operation(&self, a: u32, v: u32) -> bool {
        a == self.bank.control() && self.phase == Phase::Staged && v & EHV != 0
    }
    pub fn write(&mut self, r: &mut Registers, a: u32, v: u32, now: u64) {
        match a - self.bank.control() {
            MCR => self.control(r, v, now),
            // Tables 17-10 and 17-40. The volatile write enables are latched
            // independently. Absent sectors always read locked.
            LML | HBL | SLL if self.address.is_none() && !self.busy() => {
                let old = r.word(a);
                if old & ENABLE == 0 {
                    let select = match a - self.bank.control() {
                        LML => 0xa1a1_1111,
                        HBL => 0xb2b2_2222,
                        _ => 0xc3c3_3333,
                    };
                    if v == select {
                        r.put(a, old | ENABLE)
                    }
                } else if a - self.bank.control() != HBL {
                    r.put(
                        a,
                        ENABLE
                            | (0x0003_ffff & !self.bank.mask())
                            | (v & (0x0010_0000 | self.bank.mask())),
                    );
                }
            }
            LMS if self.address.is_none() && !self.busy() => r.put(a, v & self.bank.mask()),
            _ => {}
        }
    }
    fn selected(&self, r: &Registers) -> u32 {
        r.word(self.bank.control() + LMS)
            & !(r.word(self.bank.control() + LML) | r.word(self.bank.control() + SLL))
            & self.bank.mask()
    }
    fn control(&mut self, r: &mut Registers, v: u32, now: u64) {
        // Tables 17-8 and 17-42. PSUS reads back but cannot suspend
        // program. Only an erase can actually be suspended.
        let old = (r.word(self.bank.control()) & !((v & super::CLEARABLE) | PSUS)) | (v & PSUS);
        r.put(self.bank.control(), old);
        let change = old ^ v;
        // Command sequencing (Table 17-43). Resolve simultaneous changes in command order,
        // honoring the individual write conditions before a transition.
        if old & (ESUS | EHV | DONE) == DONE && !self.busy() {
            let choice = if change & ERS != 0 && old & PGM == 0 {
                ERS
            } else if change & PGM != 0 && old & ERS == 0 {
                PGM
            } else {
                0
            };
            if choice != 0 {
                self.clear_stage();
                r.put(self.bank.control(), old ^ choice);
                return;
            }
        }
        if change & EHV != 0 {
            if self.phase == Phase::Suspended {
                r.put(self.bank.control(), old ^ EHV);
            } else if self.phase == Phase::Staged && v & EHV != 0 {
                self.start(r, now);
            } else if matches!(self.phase, Phase::Programming | Phase::Erasing) && v & EHV == 0 {
                self.abort(r, now);
            } else if !self.busy() && old & EHV != 0 {
                r.put(self.bank.control(), old & !EHV);
                self.clear_stage();
            }
            return;
        }
        if change & ESUS != 0 && old & (ERS | EHV) == (ERS | EHV) {
            match self.phase {
                Phase::Erasing => {
                    self.phase = Phase::Suspending;
                    self.remaining = self.due.saturating_sub(now);
                    self.due = now.saturating_add(SUSPEND);
                    r.put(self.bank.control(), old | ESUS);
                }
                Phase::Suspended => {
                    self.phase = Phase::Erasing;
                    self.due = now.saturating_add(self.remaining.max(1));
                    r.put(self.bank.control(), old & !(ESUS | DONE));
                }
                _ => {}
            }
        }
    }
    fn start(&mut self, r: &mut Registers, now: u64) {
        let mcr = r.word(self.bank.control());
        r.put(self.bank.control(), (mcr | EHV) & !DONE);
        if mcr & PGM != 0 {
            self.phase = Phase::Programming;
            self.due = now.saturating_add(PROGRAM)
        } else {
            self.phase = Phase::Erasing;
            let selected = self.selected(r);
            let duration = self.bank.erase_ms(if selected == 0 {
                r.word(self.bank.control() + LMS)
            } else {
                selected
            });
            self.due = now.saturating_add(duration * 1_000 * US)
        }
    }
    fn abort(&mut self, r: &mut Registers, now: u64) {
        self.phase = Phase::Aborting;
        self.due = now.saturating_add(1);
        r.put(self.bank.control(), r.word(self.bank.control()) & !EHV);
    }
    fn program(&mut self, r: &Registers, image: &mut Arc<[u8]>, at: u64, offset: usize) -> bool {
        let sector = self.bank.sector(offset);
        if (r.word(self.bank.control() + LML) | r.word(self.bank.control() + SLL)) & sector != 0 {
            self.stats.protected += 1;
            return true;
        }
        self.stats.programs += 1;
        let bytes = &mut Arc::make_mut(image)[offset..offset + 8];
        let mut ok = true;
        for (cell, request) in bytes.iter_mut().zip(self.data) {
            let before = *cell;
            *cell &= request;
            if *cell != before {
                self.stats.last_change = Some(at);
            }
            ok &= *cell == request;
        }
        ok
    }
    fn erase(&mut self, r: &Registers, image: &mut Arc<[u8]>, at: u64) {
        let selected = self.selected(r);
        self.stats.protected +=
            u64::from((r.word(self.bank.control() + LMS) & !selected).count_ones());
        if selected == 0 {
            return;
        }
        let image = Arc::make_mut(image);
        for sector in self.bank.sectors() {
            if selected & sector.mask != 0 {
                let bytes = &mut image[sector.start..sector.start + sector.size];
                if bytes.iter().any(|&v| v != 0xff) {
                    self.stats.last_change = Some(at);
                }
                bytes.fill(0xff);
                self.stats.erased_sectors += 1;
            }
        }
    }
    pub fn advance(&mut self, r: &mut Registers, image: &mut Arc<[u8]>, now: u64) {
        if !self.busy() || self.due > now {
            return;
        }
        let at = self.due;
        self.due = NEVER;
        if self.phase == Phase::Suspending {
            self.phase = Phase::Suspended;
            self.stats.suspends += 1;
            r.put(self.bank.control(), r.word(self.bank.control()) | DONE);
            return;
        }
        let offset = self
            .address
            .expect("only an interlocked command can become busy");
        let ok = match self.phase {
            Phase::Aborting => {
                // [ASSUMPTION DFLASH-04] Interruption has no defined
                // cell pattern. Preserve the pre-operation contents.
                self.stats.interrupted += 1;
                false
            }
            Phase::Programming => self.program(r, image, at, offset),
            Phase::Erasing => {
                self.erase(r, image, at);
                true
            }
            _ => unreachable!(),
        };
        self.clear_stage();
        let mut status = r.word(self.bank.control()) | DONE;
        if ok {
            status |= PEG
        } else {
            self.stats.failures += 1;
            if status & RWE == 0 {
                r.put(self.bank.control() + ADR, offset as u32)
            }
            status &= !PEG;
        }
        r.put(self.bank.control(), status)
    }
}
