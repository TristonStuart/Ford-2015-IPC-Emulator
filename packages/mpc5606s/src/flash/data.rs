//! Single-bank user data array, PXD10RM sections 17.3.4–17.3.7.
//! This model has no file or transport API. The host supplies initial
//! bytes once and can inspect the committed copy via Peripherals.
use crate::{REFERENCE_HZ, interrupts::Interrupts, registers::Registers};
use e200::{FaultKind, Width};
use std::sync::Arc;

pub const LENGTH: usize = 64 * 1024;
pub const FIRST: u32 = 0x0080_0000;
const SECTOR: usize = 16 * 1024;
const MCR: u32 = 0xc3f8_c000;
const LML: u32 = MCR + 4;
const HBL: u32 = MCR + 8;
const SLL: u32 = MCR + 12;
const LMS: u32 = MCR + 16;
const HBS: u32 = MCR + 20;
const ADR: u32 = MCR + 24;
const PGM: u32 = 16;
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
const ERASE: u64 = 300_000 * US;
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
/// Underlying array contents are copy-on-write across checkpoints.
/// A latch contains only a double word, never the full source image.
#[derive(Clone)]
pub(crate) struct Array {
    pub bytes: Arc<[u8]>,
    pub stats: Activity,
    pub phase: Phase,
    pub due: u64,
    address: Option<usize>,
    data: [u8; 8],
    remaining: u64,
}
impl Default for Array {
    fn default() -> Self {
        Self {
            bytes: vec![0xff; LENGTH].into(),
            stats: Activity::default(),
            phase: Phase::Idle,
            due: NEVER,
            address: None,
            data: [0xff; 8],
            remaining: 0,
        }
    }
}
pub(crate) fn initialize(r: &mut Registers) {
    r.put(MCR, 0x0660_0600);
    // [ASSUMPTION DFLASH-02] A 64 KiB input does not include the
    // factory test sector. Assume erased nonvolatile lock defaults.
    r.put(LML, 0x0013_ffff);
    r.put(SLL, 0x0013_ffff);
    r.put(HBL, 0x3f);
}
pub(crate) fn handles(a: u32, w: Width) -> bool {
    w == Width::Word && matches!(a, MCR | LML | HBL | SLL | LMS | HBS | ADR)
}
pub const fn contains(a: u32) -> bool {
    a.wrapping_sub(FIRST) < LENGTH as u32
}
impl Array {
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
    pub fn peek(&self, address: u32, w: Width) -> Option<u32> {
        let offset = address.checked_sub(FIRST)? as usize;
        let src = self.bytes.get(offset..offset.checked_add(w as usize)?)?;
        let mut out = [0; 4];
        out[4 - src.len()..].copy_from_slice(src);
        Some(u32::from_be_bytes(out))
    }
    pub fn read(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        now: u64,
    ) -> Result<u32, FaultKind> {
        if self.busy() {
            // [MODEL DFLASH-03] The read-while-write selectors in PFCR1
            // occupy nonadjacent bits 16, 15 and 7 in LSB numbering.
            // A bridge error never reaches the array's own RWE latch.
            let policy = super::timing::config(r)[1];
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
                crate::ecsm::notify_data(r, irq, policy & 0x8000 == 0)
            }
            self.stats.waits += 1;
            return Err(FaultKind::WaitState);
        }
        if self.phase == Phase::Suspended
            && Self::selected(r) & (1 << ((a - FIRST) as usize / SECTOR)) != 0
        {
            // [ASSUMPTION DFLASH-04] A targeted sector is electrically
            // indeterminate. Keep the last commit and count the read.
            self.stats.indeterminate_reads += 1;
        }
        self.peek(a, w).ok_or(FaultKind::Unmapped)
    }
    /// [MODEL DFLASH-05] The first array write captures AD22:3.
    /// Following writes replace the lane selected by address bit 2.
    pub fn stage(&mut self, r: &Registers, a: u32, w: Width, value: u32) -> Result<(), FaultKind> {
        let status = r.word(MCR);
        if !contains(a)
            || w != Width::Word
            || a & 3 != 0
            || status & (ERS | PGM) == 0
            || status & (EHV | ESUS) != 0
            || status & DONE == 0
        {
            return Err(FaultKind::TransferError);
        }
        self.address.get_or_insert((a - FIRST) as usize & !7);
        if status & PGM != 0 {
            let lane = (a & 4) as usize;
            self.data[lane..lane + 4].copy_from_slice(&value.to_be_bytes());
        }
        self.phase = Phase::Staged;
        Ok(())
    }
    pub fn write(&mut self, r: &mut Registers, a: u32, v: u32, now: u64) {
        match a {
            MCR => self.control(r, v, now),
            // Table 17-40. The volatile write enables are latched
            // independently. Absent mid/high sectors always read locked.
            LML | HBL | SLL if self.address.is_none() && !self.busy() => {
                let old = r.word(a);
                if old & ENABLE == 0 {
                    let select = match a {
                        LML => 0xa1a1_1111,
                        HBL => 0xb2b2_2222,
                        _ => 0xc3c3_3333,
                    };
                    if v == select {
                        r.put(a, old | ENABLE)
                    }
                } else if a != HBL {
                    r.put(a, ENABLE | 0x0003_fff0 | (v & 0x0010_000f));
                }
            }
            LMS if self.address.is_none() && !self.busy() => r.put(a, v & 15),
            _ => {}
        }
    }
    fn selected(r: &Registers) -> u32 {
        r.word(LMS) & !(r.word(LML) | r.word(SLL)) & 15
    }
    fn control(&mut self, r: &mut Registers, v: u32, now: u64) {
        let old = r.word(MCR) & !(v & super::CLEARABLE);
        r.put(MCR, old);
        let change = old ^ v;
        // Table 17-43. Resolve simultaneous changes in command order,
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
                r.put(MCR, old ^ choice);
                return;
            }
        }
        if change & EHV != 0 {
            if self.phase == Phase::Suspended {
                r.put(MCR, old ^ EHV);
            } else if self.phase == Phase::Staged && v & EHV != 0 {
                self.start(r, now);
            } else if matches!(self.phase, Phase::Programming | Phase::Erasing) && v & EHV == 0 {
                self.abort(r, now);
            } else if !self.busy() && old & EHV != 0 {
                r.put(MCR, old & !EHV);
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
                    r.put(MCR, old | ESUS);
                }
                Phase::Suspended => {
                    self.phase = Phase::Erasing;
                    self.due = now.saturating_add(self.remaining.max(1));
                    r.put(MCR, old & !(ESUS | DONE));
                }
                _ => {}
            }
        }
    }
    fn start(&mut self, r: &mut Registers, now: u64) {
        let mcr = r.word(MCR);
        r.put(MCR, (mcr | EHV) & !DONE);
        if mcr & PGM != 0 {
            self.phase = Phase::Programming;
            self.due = now.saturating_add(PROGRAM)
        } else {
            self.phase = Phase::Erasing;
            self.due = now.saturating_add(ERASE * u64::from(Self::selected(r).count_ones()).max(1))
        }
    }
    fn abort(&mut self, r: &mut Registers, now: u64) {
        self.phase = Phase::Aborting;
        self.due = now.saturating_add(1);
        r.put(MCR, r.word(MCR) & !EHV);
    }
    fn program(&mut self, r: &Registers, at: u64, offset: usize) -> bool {
        let sector = 1 << (offset / SECTOR);
        if (r.word(LML) | r.word(SLL)) & sector != 0 {
            self.stats.protected += 1;
            return true;
        }
        self.stats.programs += 1;
        let bytes = &mut Arc::make_mut(&mut self.bytes)[offset..offset + 8];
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
    fn erase(&mut self, r: &Registers, at: u64) {
        let selected = Self::selected(r);
        self.stats.protected += u64::from((r.word(LMS) & !selected).count_ones());
        if selected == 0 {
            return;
        }
        for (i, bytes) in Arc::make_mut(&mut self.bytes)
            .as_chunks_mut::<SECTOR>()
            .0
            .iter_mut()
            .enumerate()
        {
            if selected & (1 << i) != 0 {
                if bytes.iter().any(|&v| v != 0xff) {
                    self.stats.last_change = Some(at);
                }
                bytes.fill(0xff);
                self.stats.erased_sectors += 1;
            }
        }
    }
    pub fn advance(&mut self, r: &mut Registers, now: u64) {
        if !self.busy() || self.due > now {
            return;
        }
        let at = self.due;
        self.due = NEVER;
        if self.phase == Phase::Suspending {
            self.phase = Phase::Suspended;
            self.stats.suspends += 1;
            r.put(MCR, r.word(MCR) | DONE);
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
            Phase::Programming => self.program(r, at, offset),
            Phase::Erasing => {
                self.erase(r, at);
                true
            }
            _ => unreachable!(),
        };
        self.clear_stage();
        let mut status = r.word(MCR) | DONE;
        if ok {
            status |= PEG
        } else {
            self.stats.failures += 1;
            if status & RWE == 0 {
                r.put(ADR, offset as u32)
            }
            status &= !PEG;
        }
        r.put(MCR, status)
    }
}
