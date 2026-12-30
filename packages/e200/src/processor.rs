use crate::{Bus, BusFault, ExceptionEntry, FaultKind, Registers, decode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    Bus(BusFault),
    Checkstop(BusFault),
    UnknownInstruction { bits: u32, bytes: u8 },
    // [UNIMPLEMENTED CPU-01] No guest trap model for this case.
    UndefinedDivision,
}
impl From<BusFault> for StepError {
    fn from(value: BusFault) -> Self {
        Self::Bus(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processor {
    pub regs: Registers,
    pub retired: u64,
    pub(crate) checkstop: Option<BusFault>,
}
impl Processor {
    pub fn new(entry: u32) -> Self {
        Self {
            regs: Registers {
                pc: entry,
                ..Default::default()
            },
            retired: 0,
            checkstop: None,
        }
    }

    /// Hardware-vectored interrupt entry for the modeled interrupt controller.
    pub fn external_interrupt(&mut self, vector: u16) {
        self.enter_external(0x800 + u32::from(vector) * 4)
    }
    /// Software-vector mode uses the common external input exception.
    pub fn software_vectored_interrupt(&mut self) {
        self.enter_external(0x40)
    }
    fn enter_external(&mut self, offset: u32) {
        if self.checkstop.is_some() {
            return;
        }
        let r = &mut self.regs;
        r.srr0 = r.pc;
        r.srr1 = r.msr;
        r.msr &= !Registers::EXTERNAL_ENABLE;
        r.pc = (r.ivpr & 0xfffff000).wrapping_add(offset);
    }

    /// Fetch every instruction from current memory. An unsupported word stops
    /// at its own PC. Counting only retired instructions makes budgets precise.
    #[inline]
    pub fn step(&mut self, bus: &mut impl Bus) -> Result<(), StepError> {
        self.step_event(bus).map(|_| ())
    }

    pub fn checkstop(&self) -> Option<BusFault> {
        self.checkstop
    }

    /// An exception entry consumes an execution slot without retiring the
    /// faulting instruction. Retrying a latched checkstop never touches MMIO.
    #[inline]
    pub fn step_event(&mut self, bus: &mut impl Bus) -> Result<Option<ExceptionEntry>, StepError> {
        self.step_inner(bus, None)
    }
    #[inline]
    pub fn step_cached(
        &mut self,
        bus: &mut impl Bus,
        cache: &mut crate::DecodeCache,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        self.step_inner(bus, Some(cache))
    }
    #[inline]
    fn step_inner(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        if let Some(fault) = self.checkstop {
            return Err(StepError::Checkstop(fault));
        }
        match self.execute_one(bus, cache) {
            Ok(()) => Ok(None),
            Err(StepError::Bus(fault)) if fault.kind == FaultKind::OperandAlignment => {
                Ok(Some(self.alignment_error(fault)))
            }
            Err(StepError::Bus(fault)) if fault.kind == FaultKind::TransferError => {
                self.transfer_error(fault).map(Some)
            }
            Err(other) => Err(other),
        }
    }
    #[inline]
    fn execute_one(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
    ) -> Result<(), StepError> {
        let pc = self.regs.pc;
        let hi = bus.fetch16(pc)?;
        let (bits, bytes) = if decode::is_long(hi) {
            let bits = (u32::from(hi) << 16) | u32::from(bus.fetch16(pc.wrapping_add(2))?);
            (bits, 4)
        } else {
            (u32::from(hi), 2)
        };
        let op = match cache {
            Some(c) => c.lookup(pc, bits, bytes),
            None => crate::cache::decode_word(bits, bytes),
        };
        let insn = op.ok_or(StepError::UnknownInstruction { bits, bytes })?;
        self.execute(bus, insn, pc.wrapping_add(u32::from(bytes)))?;
        self.retired += 1;
        Ok(())
    }
}
