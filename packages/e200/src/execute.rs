use crate::decode::{Alu, Condition, Instruction, Operand, Special, Target};
use crate::{Access, Bus, BusFault, FaultKind, Processor, Registers, StepError, Width, transfer};
use crate::{Exception, ExceptionEntry};

impl Registers {
    pub(crate) fn operand(&self, src: Operand) -> u32 {
        match src {
            Operand::Reg(i) => self.gpr[i as usize],
            Operand::Imm(v) => v,
        }
    }
    fn special(&mut self, which: Special) -> &mut u32 {
        match which {
            Special::Lr => &mut self.lr,
            Special::Ctr => &mut self.ctr,
            Special::Cr => &mut self.cr,
            Special::Msr => &mut self.msr,
            Special::Xer => &mut self.xer,
            Special::Srr0 => &mut self.srr0,
            Special::Srr1 => &mut self.srr1,
            Special::Csrr0 => &mut self.csrr0,
            Special::Csrr1 => &mut self.csrr1,
            Special::Dear => &mut self.dear,
            Special::Esr => &mut self.esr,
            Special::Mcsr => &mut self.mcsr,
            Special::Ivpr => &mut self.ivpr,
        }
    }
    #[inline]
    fn calculate(&mut self, op: Alu, x: u32, y: u32) -> Result<u32, StepError> {
        use Alu::*;
        Ok(match op {
            Add => x.wrapping_add(y),
            AddWithCarry => {
                let (sum, carry) = x.overflowing_add(y);
                self.set_carry(carry);
                sum
            }
            AddZeroExtended => {
                let (sum, carry) = x.overflowing_add(u32::from(self.xer & Self::CARRY != 0));
                self.set_carry(carry);
                sum
            }
            Sub => x.wrapping_sub(y),
            ReverseSub => y.wrapping_sub(x),
            SubFromWithCarry => {
                self.set_carry(y >= x);
                y.wrapping_sub(x)
            }
            Mul => x.wrapping_mul(y),
            MulHigh => ((i64::from(x as i32) * i64::from(y as i32)) >> 32) as u32,
            MulHighUnsigned => ((u64::from(x) * u64::from(y)) >> 32) as u32,
            Div => (x as i32)
                .checked_div(y as i32)
                .ok_or(StepError::UndefinedDivision)? as u32,
            DivUnsigned => x.checked_div(y).ok_or(StepError::UndefinedDivision)?,
            And => x & y,
            Or => x | y,
            Xor => x ^ y,
            AndNot => x & !y,
            OrNot => x | !y,
            Nor => !(x | y),
            Nand => !(x & y),
            Equivalent => !(x ^ y),
            Shl => x.checked_shl(y & 63).unwrap_or(0),
            Shr => x.checked_shr(y & 63).unwrap_or(0),
            ShrSigned => {
                let count = y & 63;
                let lost = x & 1u32.checked_shl(count).unwrap_or(0).wrapping_sub(1) != 0;
                self.set_carry((x as i32) < 0 && lost);
                ((x as i32) >> count.min(31)) as u32
            }
            Rotate => x.rotate_left(y),
            CountZeros => x.leading_zeros(),
            ExtendByte => x as i8 as u32,
            ExtendHalf => x as i16 as u32,
        })
    }
}

impl Instruction {
    fn privileged(self) -> bool {
        use Instruction::*;
        use Special::*;
        match self {
            SetInterrupts(_) | ReturnFromInterrupt | ReturnFromCritical => true,
            ReadSpecial(_, reg) | WriteSpecial(reg, _) => !matches!(reg, Cr | Lr | Ctr | Xer),
            _ => false,
        }
    }
}
pub(crate) fn should_trap(options: u8, x: u32, y: u32) -> bool {
    (options & 16 != 0 && (x as i32) < (y as i32))
        || (options & 8 != 0 && (x as i32) > (y as i32))
        || (options & 4 != 0 && x == y)
        || (options & 2 != 0 && x < y)
        || (options & 1 != 0 && x > y)
}

impl Processor {
    #[inline]
    pub(crate) fn execute(
        &mut self,
        bus: &mut impl Bus,
        insn: Instruction,
        mut next: u32,
    ) -> Result<Option<ExceptionEntry>, StepError> {
        use Instruction::*;
        if self.regs.msr & Registers::PROBLEM_STATE != 0 && insn.privileged() {
            return Ok(Some(
                self.program_entry(Exception::PrivilegedInstruction, next),
            ));
        }
        let r = &mut self.regs;
        match insn {
            Nop => {}
            // [MODEL CPU-05] The host executes in order and re-fetches
            // each instruction. No speculative bytes need discarding.
            Synchronize => {}
            Illegal => {
                return Ok(Some(
                    self.program_entry(Exception::IllegalInstruction, next),
                ));
            }
            SystemCall => return Ok(Some(self.program_entry(Exception::SystemCall, next))),
            TrapWord {
                options,
                left,
                right,
            } => {
                if should_trap(options, r.gpr[left as usize], r.gpr[right as usize]) {
                    return Ok(Some(self.program_entry(Exception::Trap, next)));
                }
            }
            Arithmetic {
                op,
                dst,
                left,
                right,
                record,
            } => {
                let v = r.calculate(op, r.operand(left), r.operand(right))?;
                r.gpr[dst as usize] = v;
                if record {
                    r.compare(0, (v as i32).cmp(&0))
                }
            }
            Compare {
                field,
                left,
                right,
                signed,
                half,
            } => {
                let x = r.gpr[left as usize];
                let y = r.operand(right);
                let order = match (half, signed) {
                    (true, true) => (x as i16).cmp(&(y as i16)),
                    (true, false) => (x as u16).cmp(&(y as u16)),
                    (false, true) => (x as i32).cmp(&(y as i32)),
                    (false, false) => x.cmp(&y),
                };
                r.compare(field, order)
            }
            Test { src, mask } => r.compare(0, (r.gpr[src as usize] & mask).cmp(&0)),
            Branch {
                target,
                condition,
                link,
            } => {
                let take = r.branch_taken(condition);
                if matches!(
                    condition,
                    Condition::NonzeroCounter | Condition::ZeroCounter
                ) {
                    r.ctr = r.ctr.wrapping_sub(1)
                }
                let dest = match target {
                    Target::Relative(delta) => r.pc.wrapping_add_signed(delta),
                    Target::Counter => r.ctr & !1,
                    Target::Link => r.lr & !1,
                };
                if link {
                    r.lr = next
                }
                if take {
                    next = dest
                }
            }
            ReturnFromCritical => {
                next = r.csrr0 & !1;
                r.msr = r.csrr1;
            }
            ReturnFromInterrupt => {
                next = r.srr0 & !1;
                r.msr = r.srr1
            }
            Transfer {
                load,
                reg,
                base,
                offset,
                width,
                signed,
                update,
            } => {
                let address = r.operand(base).wrapping_add(r.operand(offset));
                if load {
                    let v = transfer::read(bus, address, width)?;
                    r.gpr[reg as usize] = if signed { v as i16 as u32 } else { v };
                } else {
                    transfer::write(bus, address, width, r.gpr[reg as usize] & width.mask())?
                }
                if update && let Operand::Reg(i) = base {
                    r.gpr[i as usize] = address
                }
            }
            Multiple {
                load,
                reg,
                base,
                offset,
            } => {
                let mut address = r.operand(base).wrapping_add(offset);
                if address & 3 != 0 {
                    return Err(StepError::Bus(BusFault {
                        address,
                        width: Width::Word,
                        access: if load { Access::Read } else { Access::Write },
                        kind: FaultKind::OperandAlignment,
                    }));
                }
                for slot in &mut r.gpr[reg as usize..] {
                    if load {
                        *slot = bus.read(address, Width::Word)?
                    } else {
                        bus.write(address, Width::Word, *slot)?
                    }
                    address = address.wrapping_add(4);
                }
            }
            RotateMask {
                dst,
                src,
                shift,
                mask,
                insert,
            } => {
                let v = r.gpr[src as usize].rotate_left(shift.into()) & mask;
                let old = r.gpr[dst as usize];
                r.gpr[dst as usize] = if insert { old & !mask | v } else { v };
            }
            Select { dst, bit, yes, no } => {
                r.gpr[dst as usize] = if r.flag(bit) {
                    r.operand(yes)
                } else {
                    r.gpr[no as usize]
                }
            }
            ReadSpecial(dst, s) => r.gpr[dst as usize] = *r.special(s),
            WriteSpecial(Special::Mcsr, src) => r.mcsr &= !r.gpr[src as usize],
            WriteSpecial(s, src) => *r.special(s) = r.gpr[src as usize],
            SetInterrupts(enabled) => {
                r.msr = (r.msr & !Registers::EXTERNAL_ENABLE)
                    | if enabled {
                        Registers::EXTERNAL_ENABLE
                    } else {
                        0
                    }
            }
            WriteCondition { fields, src } => {
                for n in 0..8 {
                    if fields & (1 << n) != 0 {
                        let mask = 15 << (n * 4);
                        r.cr = (r.cr & !mask) | (r.gpr[src as usize] & mask)
                    }
                }
            }
            ConditionBit {
                op,
                dst,
                left,
                right,
            } => {
                let x = u32::from(r.flag(left));
                let y = u32::from(r.flag(right));
                let bit = r.calculate(op, x, y)? & 1;
                r.cr = (r.cr & !(1 << (31 - dst))) | bit << (31 - dst);
            }
            MoveField { dst, src } => {
                let field = (r.cr >> (28 - 4 * src)) & 15;
                let shift = 28 - 4 * dst;
                r.cr = (r.cr & !(15 << shift)) | field << shift;
            }
        }
        r.pc = next;
        Ok(None)
    }
}
