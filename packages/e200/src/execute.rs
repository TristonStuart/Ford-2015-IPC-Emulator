use crate::decode::{Condition, Instruction, Operand, Special, Target};
use crate::{Access, Bus, BusFault, FaultKind, Processor, Registers, StepError, Width, transfer};
use crate::{Exception, ExceptionEntry};

impl Registers {
    pub(crate) fn operand(&self, src: Operand) -> u32 {
        match src {
            Operand::Reg(i) => self.gpr[i as usize],
            Operand::Imm(v) => v,
        }
    }
}

impl Instruction {
    fn privileged(self) -> bool {
        use Instruction::*;
        match self {
            SetInterrupts(_) | ReturnFromInterrupt | ReturnFromCritical | ReturnFromDebug => true,
            ReadSpecial(_, reg) | WriteSpecial(reg, _) => reg.privileged(),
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
    #[inline(always)]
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
                overflow,
            } => {
                let v = r.calculate(op, r.operand(left), r.operand(right), overflow)?;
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
            Reservation {
                load,
                reg,
                base,
                index,
            } => {
                // [MODEL CPU-06] e200z0RM 3.4. Without an active
                // reservation a conditional store generates no bus
                // access, including when the address is unaligned.
                let mut stored = false;
                if load || r.hid1 & Registers::ATS != 0 {
                    let address = r.operand(base).wrapping_add(r.gpr[index as usize]);
                    if address & 3 != 0 {
                        return Err(StepError::Bus(BusFault {
                            address,
                            width: Width::Word,
                            access: if load { Access::Read } else { Access::Write },
                            kind: FaultKind::OperandAlignment,
                        }));
                    }
                    if load {
                        r.gpr[reg as usize] = bus.load_reserved(address)?;
                        r.hid1 |= Registers::ATS;
                    } else {
                        stored = bus.store_conditional(address, r.gpr[reg as usize])?;
                        r.hid1 &= !Registers::ATS;
                    }
                }
                if !load {
                    r.cr = (r.cr & 0x0fff_ffff) | (u32::from(stored) << 29) | ((r.xer >> 31) << 28);
                }
            }
            ReturnFromDebug => {
                if r.hid0 & Registers::DEBUG_APU == 0 {
                    return Ok(Some(
                        self.program_entry(Exception::IllegalInstruction, next),
                    ));
                }
                next = r.dsrr0 & !1;
                r.msr = r.dsrr1;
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
                reverse,
            } => {
                let convert = |value: u32| {
                    if !reverse {
                        value
                    } else if width == Width::Word {
                        value.swap_bytes()
                    } else {
                        u32::from((value as u16).swap_bytes())
                    }
                };
                let address = r.operand(base).wrapping_add(r.operand(offset));
                if load {
                    let v = convert(transfer::read(bus, address, width)?);
                    r.gpr[reg as usize] = if signed { v as i16 as u32 } else { v };
                } else {
                    transfer::write(
                        bus,
                        address,
                        width,
                        convert(r.gpr[reg as usize] & width.mask()),
                    )?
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
            ReadSpecial(_, Special::Absent(_)) | WriteSpecial(Special::Absent(_), _) => {
                return Ok(Some(
                    self.program_entry(Exception::IllegalInstruction, next),
                ));
            }
            ReadSpecial(dst, s) => r.gpr[dst as usize] = r.read_special(s, self.identity)?,
            WriteSpecial(s, _) if s.read_only() => {
                return Ok(Some(
                    self.program_entry(Exception::IllegalInstruction, next),
                ));
            }
            WriteSpecial(s, src) => r.write_special(s, r.gpr[src as usize])?,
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
                let bit = r.calculate(op, x, y, false)? & 1;
                r.cr = (r.cr & !(1 << (31 - dst))) | bit << (31 - dst);
            }
            MoveXer(dst) => {
                let shift = 28 - 4 * dst;
                r.cr = (r.cr & !(15 << shift)) | ((r.xer >> 28) << shift);
                r.xer &= 0x0fffffff;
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
