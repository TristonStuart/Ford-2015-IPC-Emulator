use crate::{Bus, BusFault, ExceptionEntry, FaultKind, Registers, decode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    Bus(BusFault),
    Checkstop(BusFault),
    UnknownInstruction { bits: u32, bytes: u8 },
    MissingIdentity(u16),
    UnsupportedRegister(u16),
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
    pub identity: crate::Identity,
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
            identity: Default::default(),
            checkstop: None,
        }
    }

    /// Assert the core reset input without removing power. e200z0RM
    /// Table 2-14 distinguishes retained state from power-on values.
    /// The board is responsible for selecting the reset entry.
    pub fn functional_reset(&mut self, entry: u32) {
        self.regs.pc = entry;
        self.regs.msr = 0;
        self.regs.xer = 0;
        self.regs.esr = 0;
        self.regs.mcsr = 0;
        self.regs.pid = 0;
        self.regs.hid0 = 0;
        self.regs.hid1 = 0;
        self.regs.bucsr = 0;
        self.checkstop = None;
        self.retired = 0;
    }

    /// External p_rsrv_clr input. An attached bus can cancel a local
    /// reservation independently of the guest's next store.
    pub fn clear_reservation(&mut self) {
        self.regs.hid1 &= !Registers::ATS;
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
        if self.regs.hid0 & Registers::ICR != 0 {
            self.clear_reservation()
        }
        let r = &mut self.regs;
        r.srr0 = r.pc;
        r.srr1 = r.msr;
        // Table 5-12 saves all of MSR, including the interrupted
        // privilege state. The handler enters supervisor state.
        r.msr &= crate::exceptions::SAVED_MSR_BITS;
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

    /// A fault consumes a slot without retiring. A system call completes
    /// at its next PC. Retrying a latched checkstop never touches MMIO.
    #[inline]
    pub fn step_event(&mut self, bus: &mut impl Bus) -> Result<Option<ExceptionEntry>, StepError> {
        self.step_inner(bus, None, None)
    }
    // Keep the optional pipeline and the bus concrete in the caller's
    // execution loop. Crossing a call boundary here moved every slot's
    // operands and cost record on arm64. See docs/performance.md.
    #[inline(always)]
    pub fn step_cached(
        &mut self,
        bus: &mut impl Bus,
        cache: &mut crate::DecodeCache,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        self.step_inner(bus, Some(cache), None)
    }
    #[inline(always)]
    pub fn step_timed(
        &mut self,
        bus: &mut impl Bus,
        cache: &mut crate::DecodeCache,
        pipeline: &mut crate::timing::Pipeline,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        pipeline.last = crate::timing::Cost {
            pc: self.regs.pc,
            cycles: 1,
            ..Default::default()
        };
        let result = self.step_inner(bus, Some(cache), Some(pipeline));
        if !matches!(result, Ok(None)) {
            pipeline.flush()
        }
        result
    }
    #[inline(always)]
    fn step_inner(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
        pipeline: Option<&mut crate::timing::Pipeline>,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        if let Some(fault) = self.checkstop {
            return Err(StepError::Checkstop(fault));
        }
        match self.execute_one(bus, cache, pipeline) {
            Ok(entry) => Ok(entry),
            Err(StepError::Bus(fault)) if fault.kind == FaultKind::OperandAlignment => {
                Ok(Some(self.alignment_error(fault)))
            }
            Err(StepError::Bus(fault)) if fault.kind == FaultKind::TransferError => {
                self.transfer_error(fault).map(Some)
            }
            Err(other) => Err(other),
        }
    }
    #[inline(always)]
    fn execute_one(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
        pipeline: Option<&mut crate::timing::Pipeline>,
    ) -> Result<Option<ExceptionEntry>, StepError> {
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
        if let Some(pipeline) = pipeline {
            pipeline.issue(&self.regs, insn, bytes)
        }
        let entry = self.execute(bus, insn, pc.wrapping_add(u32::from(bytes)))?;
        if entry.is_none_or(ExceptionEntry::completed) {
            self.retired += 1
        }
        Ok(entry)
    }
}
