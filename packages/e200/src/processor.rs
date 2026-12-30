use crate::{Bus, BusFault, Registers, decode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    Bus(BusFault),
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
}
impl Processor {
    pub fn new(entry: u32) -> Self {
        Self {
            regs: Registers {
                pc: entry,
                ..Default::default()
            },
            retired: 0,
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
        let pc = self.regs.pc;
        let hi = bus.fetch16(pc)?;
        let (op, bits, bytes) = if decode::is_long(hi) {
            let bits = (u32::from(hi) << 16) | u32::from(bus.fetch16(pc.wrapping_add(2))?);
            (decode::long(bits), bits, 4)
        } else {
            (decode::short(hi), u32::from(hi), 2)
        };
        let insn = op.ok_or(StepError::UnknownInstruction { bits, bytes })?;
        self.execute(bus, insn, pc.wrapping_add(u32::from(bytes)))?;
        self.retired += 1;
        Ok(())
    }
}
