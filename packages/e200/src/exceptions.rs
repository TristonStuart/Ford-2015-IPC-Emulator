//! e200z0h synchronous external termination. See e200z0RM tables 5-2,
//! 5-7 and 5-9 through 5-11. Unknown hardware stays a host model gap.
use crate::{Access, BusFault, Processor, Registers, StepError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exception {
    MachineCheck,
    DataStorage,
    InstructionStorage,
    Alignment,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExceptionEntry {
    pub kind: Exception,
    pub fault: BusFault,
    pub pc: u32,
    pub vector: u32,
}
const CE: u32 = 1 << 17;
const DE: u32 = 1 << 9;
const RI: u32 = 2;
const ST: u32 = 1 << 23;
const VLEMI: u32 = 1 << 5;
const XTE: u32 = 1;

impl Processor {
    /// e200z0RM table 5-13. An unaligned multiple transfer raises
    /// IVOR5 before any register or memory beat is transferred.
    pub(super) fn alignment_error(&mut self, fault: BusFault) -> ExceptionEntry {
        let r = &mut self.regs;
        let pc = r.pc;
        r.srr0 = pc;
        r.srr1 = r.msr;
        r.msr &= CE | Registers::MACHINE_CHECK_ENABLE | DE | RI;
        r.esr = VLEMI | if fault.access == Access::Write { ST } else { 0 };
        r.dear = fault.address;
        r.pc = (r.ivpr & 0xfffff000) | 0x50;
        ExceptionEntry {
            kind: Exception::Alignment,
            fault,
            pc,
            vector: r.pc,
        }
    }

    // [MODEL CPU-02] Treat modeled peripheral errors as precise bus
    // terminations. The core does not infer bus faults from unsupported
    // instructions, missing models or host-side validation failures.
    pub(super) fn transfer_error(&mut self, fault: BusFault) -> Result<ExceptionEntry, StepError> {
        let r = &mut self.regs;
        let pc = r.pc;
        let msr = r.msr;
        let (kind, offset) = if msr & Registers::EXTERNAL_ENABLE != 0 {
            r.srr0 = pc;
            r.srr1 = msr;
            r.msr = msr & (CE | Registers::MACHINE_CHECK_ENABLE | DE | RI);
            r.esr = VLEMI | XTE;
            if fault.access == Access::Fetch {
                (Exception::InstructionStorage, 0x30)
            } else {
                r.dear = fault.address;
                if fault.access == Access::Write {
                    r.esr |= ST;
                }
                (Exception::DataStorage, 0x20)
            }
        } else if msr & Registers::MACHINE_CHECK_ENABLE != 0 {
            // The z0h uses CSRR0/1. Use the issuing instruction for
            // best-effort state and leave debug enable at its prior value.
            r.csrr0 = pc;
            r.csrr1 = msr;
            r.msr = msr & DE;
            r.mcsr |= match fault.access {
                Access::Fetch => 1 << 4,
                Access::Read => 1 << 3,
                Access::Write => 1 << 2,
            };
            (Exception::MachineCheck, 0x10)
        } else {
            // [MODEL CPU-03] Checkstop latches at the core. Only the
            // attached board or the host can reset the processor.
            self.checkstop = Some(fault);
            return Err(StepError::Checkstop(fault));
        };
        r.pc = (r.ivpr & 0xfffff000) | offset;
        Ok(ExceptionEntry {
            kind,
            fault,
            pc,
            vector: r.pc,
        })
    }
}
