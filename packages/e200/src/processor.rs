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

// [MODEL CPU-07] A bus wait interrupts one instruction in progress.
// Do not refetch completed halfwords or repeat an accepted operand.
// The optional allocation keeps this rare state out of the hot path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    Checkstop(BusFault),
    Fetch {
        pc: u32,
        high: u16,
    },
    Operand {
        pc: u32,
        bits: u32,
        length: u8,
        pipeline: Option<crate::timing::Pipeline>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processor {
    pub regs: Registers,
    pub identity: crate::Identity,
    pub retired: u64,
    held: Option<Box<Held>>,
    pub(crate) partial: crate::transfer::Progress,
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
            held: None,
            partial: Default::default(),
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
        self.held = None;
        self.partial = Default::default();
        self.retired = 0;
    }

    /// External p_rsrv_clr input. An attached bus can cancel a local
    /// reservation independently of the guest's next store.
    pub fn clear_reservation(&mut self) {
        self.regs.hid1 &= !Registers::ATS;
    }
    /// Hardware-vectored interrupt entry for the modeled interrupt controller.
    /// A held instruction has no delivery boundary yet. The board
    /// keeps the request pending until a completed instruction.
    pub fn external_interrupt(&mut self, vector: u16) {
        self.enter_external(0x800 + u32::from(vector) * 4)
    }
    /// Software-vector mode uses the common external input exception.
    pub fn software_vectored_interrupt(&mut self) {
        self.enter_external(0x40)
    }
    fn enter_external(&mut self, offset: u32) {
        if self.held.is_some() {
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

    /// Fetch each newly issued instruction from current memory. A held
    /// transfer retains its original bits. An unsupported word stops
    /// at its own PC. Counting only retired instructions makes budgets precise.
    #[inline]
    pub fn step(&mut self, bus: &mut impl Bus) -> Result<(), StepError> {
        self.step_event(bus).map(|_| ())
    }

    pub fn checkstop(&self) -> Option<BusFault> {
        match self.held.as_deref() {
            Some(Held::Checkstop(f)) => Some(*f),
            _ => None,
        }
    }
    pub(crate) fn latch_checkstop(&mut self, fault: BusFault) {
        self.held = Some(Box::new(Held::Checkstop(fault)));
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
        let result = self.step_inner(bus, Some(cache), Some(pipeline));
        if !matches!(
            result,
            Ok(None)
                | Err(StepError::Bus(BusFault {
                    kind: FaultKind::WaitState,
                    ..
                }))
        ) {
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
        let result = if self.held.is_some() {
            self.resume(bus, cache, pipeline)
        } else {
            self.execute_one(bus, cache, pipeline)
        };
        match result {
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
        let hi = match bus.fetch16(pc) {
            Ok(v) => v,
            Err(f) => return Self::not_issued(pipeline, pc, f.into()),
        };
        self.decode_and_execute(bus, cache, pipeline, hi)
    }
    #[cold]
    #[inline(never)]
    fn resume(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
        mut pipeline: Option<&mut crate::timing::Pipeline>,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        let current = self.regs.pc;
        if let Some(fault) = self.checkstop() {
            return Self::not_issued(pipeline, current, StepError::Checkstop(fault));
        }
        match *self.held.take().expect("only a held issue is resumed") {
            Held::Fetch { pc, high } if pc == current => {
                self.decode_and_execute(bus, cache, pipeline, high)
            }
            Held::Operand {
                pc,
                bits,
                length,
                pipeline: prior,
            } if pc == current => {
                let op = crate::cache::decode_word(bits, length)
                    .expect("previously decoded waiting instruction");
                if let Some(pipe) = pipeline.as_deref_mut() {
                    if let Some(state) = prior {
                        *pipe = state
                    } else {
                        pipe.issue(&self.regs, op, length)
                    }
                }
                self.finish(bus, op, bits, length, pipeline)
            }
            _ => {
                self.partial = Default::default();
                self.execute_one(bus, cache, pipeline)
            }
        }
    }
    #[inline(always)]
    fn decode_and_execute(
        &mut self,
        bus: &mut impl Bus,
        cache: Option<&mut crate::DecodeCache>,
        pipeline: Option<&mut crate::timing::Pipeline>,
        hi: u16,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        let pc = self.regs.pc;
        let (bits, bytes) = if decode::is_long(hi) {
            let low = match bus.fetch16(pc.wrapping_add(2)) {
                Ok(low) => low,
                Err(fault) => {
                    if fault.kind == FaultKind::WaitState {
                        self.held = Some(Box::new(Held::Fetch { pc, high: hi }));
                    }
                    return Self::not_issued(pipeline, pc, fault.into());
                }
            };
            let bits = (u32::from(hi) << 16) | u32::from(low);
            (bits, 4)
        } else {
            (u32::from(hi), 2)
        };
        let op = match cache {
            Some(c) => c.lookup(pc, bits, bytes),
            None => crate::cache::decode_word(bits, bytes),
        };
        let Some(insn) = op else {
            return Self::not_issued(pipeline, pc, StepError::UnknownInstruction { bits, bytes });
        };
        let mut pipeline = pipeline;
        if let Some(pipe) = pipeline.as_deref_mut() {
            pipe.issue(&self.regs, insn, bytes)
        }
        self.finish(bus, insn, bits, bytes, pipeline)
    }
    #[cold]
    fn not_issued(
        pipeline: Option<&mut crate::timing::Pipeline>,
        pc: u32,
        error: StepError,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        if let Some(pipe) = pipeline {
            pipe.last = crate::timing::Cost {
                pc,
                cycles: 1,
                ..Default::default()
            }
        }
        Err(error)
    }
    #[inline(always)]
    fn finish(
        &mut self,
        bus: &mut impl Bus,
        op: decode::Instruction,
        bits: u32,
        length: u8,
        pipeline: Option<&mut crate::timing::Pipeline>,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        let pc = self.regs.pc;
        let entry = match self.execute(bus, op, pc.wrapping_add(u32::from(length))) {
            Ok(entry) => entry,
            Err(error) => return self.failed_operand(pc, bits, length, pipeline, error),
        };
        if entry.is_none_or(ExceptionEntry::completed) {
            self.retired += 1
        }
        Ok(entry)
    }
    #[cold]
    #[inline(never)]
    fn failed_operand(
        &mut self,
        pc: u32,
        bits: u32,
        length: u8,
        pipeline: Option<&mut crate::timing::Pipeline>,
        error: StepError,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        if matches!(error, StepError::Bus(f) if f.kind == FaultKind::WaitState) {
            self.held = Some(Box::new(Held::Operand {
                pc,
                bits,
                length,
                pipeline: pipeline.map(|p| *p),
            }));
        } else {
            self.partial = Default::default()
        }
        Err(error)
    }
}
