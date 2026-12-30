//! e200z0h synchronous exceptions. See e200z0RM tables 5-2, 5-7,
//! 5-9 through 5-11 and 5-13 through 5-15.
use crate::{Access, BusFault, Processor, Registers, StepError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exception {
    MachineCheck,
    DataStorage,
    InstructionStorage,
    Alignment,
    IllegalInstruction,
    PrivilegedInstruction,
    Trap,
    SystemCall,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExceptionEntry {
    pub kind: Exception,
    /// Program interrupts and system calls have no faulting data address.
    pub fault: Option<BusFault>,
    pub pc: u32,
    pub vector: u32,
}
impl ExceptionEntry {
    /// [MODEL CPU-05] System calls complete and resume at the next PC.
    /// Other synchronous exceptions leave the attempted slot unretired.
    pub fn completed(self) -> bool {
        self.kind == Exception::SystemCall
    }
}
const CE: u32 = 1 << 17;
const DE: u32 = 1 << 9;
const RI: u32 = 2;
pub(crate) const SAVED_MSR_BITS: u32 = CE | Registers::MACHINE_CHECK_ENABLE | DE | RI;
const ST: u32 = 1 << 23;
const VLEMI: u32 = 1 << 5;
const XTE: u32 = 1;

impl Processor {
    pub(super) fn program_entry(&mut self, reason: Exception, next: u32) -> ExceptionEntry {
        let (offset, syndrome) = match reason {
            Exception::IllegalInstruction => (0x60, 1 << 27),
            Exception::PrivilegedInstruction => (0x60, 1 << 26),
            Exception::Trap => (0x60, 1 << 25),
            Exception::SystemCall => (0x80, 0),
            _ => unreachable!("program entry requires a software cause"),
        };
        let r = &mut self.regs;
        let pc = r.pc;
        r.srr0 = if reason == Exception::SystemCall {
            next
        } else {
            pc
        };
        r.srr1 = r.msr;
        r.msr &= SAVED_MSR_BITS;
        r.esr = VLEMI | syndrome;
        r.pc = (r.ivpr & 0xfffff000) | offset;
        ExceptionEntry {
            kind: reason,
            pc,
            vector: r.pc,
            fault: None,
        }
    }

    /// e200z0RM table 5-13. An unaligned multiple or reserved-word transfer raises
    /// IVOR5 before any register or memory beat is transferred.
    pub(super) fn alignment_error(&mut self, fault: BusFault) -> ExceptionEntry {
        let r = &mut self.regs;
        let pc = r.pc;
        r.srr0 = pc;
        r.srr1 = r.msr;
        r.msr &= SAVED_MSR_BITS;
        r.esr = VLEMI | if fault.access == Access::Write { ST } else { 0 };
        r.dear = fault.address;
        r.pc = (r.ivpr & 0xfffff000) | 0x50;
        ExceptionEntry {
            kind: Exception::Alignment,
            fault: Some(fault),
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
            r.msr = msr & SAVED_MSR_BITS;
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
            // best-effort state. HID0 selects whether DE survives.
            r.csrr0 = pc;
            r.csrr1 = msr;
            let debug = Registers::DEBUG_APU | Registers::CLEAR_DEBUG_MACHINE_CHECK;
            r.msr = if r.hid0 & debug == Registers::DEBUG_APU {
                msr & DE
            } else {
                0
            };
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
            fault: Some(fault),
            pc,
            vector: r.pc,
        })
    }
}
