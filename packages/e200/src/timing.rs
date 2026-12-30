//! Instruction timing estimates for an in-order e200z0. Based on the
//! core manual §§4.2.2 and 4.7. This module never consults board
//! addresses, instruction labels or a wall clock.
use crate::Registers;
use crate::decode::{Alu, Condition, Instruction, Operand, Special};

/// Contiguous effective range touched by the instruction. The bus still
/// performs real reads and writes separately, including split accesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataAccess {
    pub address: u32,
    pub bytes: u32,
    pub store: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub pc: u32,
    pub length: u8,
    pub cycles: u32,
    pub address_stall: bool,
    pub split: bool,
    pub data: Option<DataAccess>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pipeline {
    previous_load: Option<u8>,
    pub last: Cost,
}

impl Registers {
    #[inline]
    pub(crate) fn branch_taken(&self, c: Condition) -> bool {
        match c {
            Condition::Always => true,
            Condition::Flag { bit, set } => self.flag(bit) == set,
            Condition::NonzeroCounter => self.ctr.wrapping_sub(1) != 0,
            Condition::ZeroCounter => self.ctr == 1,
        }
    }
}

impl Pipeline {
    /// Forget the preceding load across exception or interrupt entry.
    pub fn flush(&mut self) {
        self.previous_load = None
    }

    #[inline(always)]
    pub(crate) fn issue(&mut self, r: &Registers, op: Instruction, length: u8) {
        use Instruction::*;
        let mut slot = Cost {
            pc: r.pc,
            length,
            ..Cost::default()
        };
        let previous = self.previous_load.take();
        let dependency = |operand: Operand| matches!(operand,Operand::Reg(n) if previous==Some(n));
        // [ASSUMPTION CPU-04] One issue slot per simple operation.
        // Taken branches pay a refill, load-to-address stalls one
        // cycle, and a split transfer occupies one extra bus beat.
        let base = match op {
            Branch { condition, .. } => 1 + u32::from(r.branch_taken(condition)),
            ReturnFromCritical | ReturnFromInterrupt | ReturnFromDebug | SystemCall => 3,
            TrapWord {
                options,
                left,
                right,
            } if crate::execute::should_trap(
                options,
                r.gpr[left as usize],
                r.gpr[right as usize],
            ) =>
            {
                3
            }
            SetInterrupts(_) | WriteSpecial(Special::Msr, _) => 2,
            Reservation {
                load,
                reg,
                base,
                index,
            } => {
                if load || r.hid1 & Registers::ATS != 0 {
                    let address = r.operand(base).wrapping_add(r.gpr[index as usize]);
                    if address & 3 == 0 {
                        slot.data = Some(DataAccess {
                            address,
                            bytes: 4,
                            store: !load,
                        });
                        slot.address_stall = dependency(base) || previous == Some(index);
                        if load {
                            self.previous_load = Some(reg)
                        }
                    }
                }
                1
            }
            Transfer {
                load,
                reg,
                base,
                offset,
                width,
                ..
            } => {
                let address = r.operand(base).wrapping_add(r.operand(offset));
                let bytes = width as u32;
                slot.data = Some(DataAccess {
                    address,
                    bytes,
                    store: !load,
                });
                slot.split = (address & 3) + bytes > 4;
                slot.address_stall = dependency(base) || dependency(offset);
                if load {
                    self.previous_load = Some(reg)
                }
                1
            }
            Multiple {
                load,
                reg,
                base,
                offset,
            } => {
                let address = r.operand(base).wrapping_add(offset);
                let words = 32 - u32::from(reg);
                if address & 3 != 0 {
                    1
                } else {
                    slot.data = Some(DataAccess {
                        address,
                        bytes: words * 4,
                        store: !load,
                    });
                    slot.address_stall = dependency(base);
                    if load {
                        self.previous_load = Some(31)
                    }
                    1 + words
                }
            }
            Arithmetic {
                op: kind @ (Alu::Mul | Alu::MulHigh | Alu::MulHighUnsigned),
                right,
                ..
            } => {
                let multiplier = r.operand(right);
                // Eight-bit partial products. Sign extension can give
                // an early out. Exact operand selection is unmeasured.
                let bits = if (multiplier as i32) < 0 && kind != Alu::MulHighUnsigned {
                    (!multiplier).leading_zeros()
                } else {
                    multiplier.leading_zeros()
                };
                (32 - bits).div_ceil(8).max(1)
            }
            Arithmetic {
                op: kind @ (Alu::Div | Alu::DivUnsigned),
                left,
                right,
                ..
            } => {
                let magnitude = |v: u32| {
                    if kind == Alu::Div {
                        (v as i32).unsigned_abs()
                    } else {
                        v
                    }
                };
                let n = magnitude(r.operand(left));
                let d = magnitude(r.operand(right));
                // Estimate the number of active quotient bits inside
                // the documented 5..34-cycle envelope.
                (5 + d.leading_zeros().saturating_sub(n.leading_zeros())).min(34)
            }
            _ => 1,
        };
        slot.cycles = base + u32::from(slot.address_stall) + u32::from(slot.split);
        self.last = slot;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Width;
    use crate::decode::{Instruction::*, Operand::*, Target};
    fn mem(load: bool, base: u8, offset: Operand) -> Instruction {
        Transfer {
            load,
            reg: 3,
            base: Reg(base),
            offset,
            width: Width::Word,
            signed: false,
            update: false,
            reverse: false,
        }
    }
    #[test]
    fn loaded_address_stalls_only_the_next_reference_and_not_forwarded_store_data() {
        let mut p = Pipeline::default();
        let r = Registers::default();
        p.issue(&r, mem(true, 4, Imm(0)), 4);
        assert_eq!(p.last.cycles, 1);
        p.issue(&r, mem(false, 5, Imm(0)), 4);
        assert_eq!(p.last.cycles, 1);
        p.issue(&r, mem(true, 5, Imm(0)), 4);
        p.issue(&r, mem(false, 3, Imm(0)), 4);
        assert!(p.last.address_stall);
        assert_eq!(p.last.cycles, 2);
        p.issue(&r, mem(true, 4, Imm(0)), 4);
        p.issue(&r, mem(false, 4, Reg(3)), 4);
        assert_eq!(p.last.cycles, 2);
        p.issue(&r, mem(true, 4, Imm(0)), 4);
        p.flush();
        p.issue(&r, mem(false, 3, Imm(3)), 4);
        assert_eq!(p.last.cycles, 2);
        assert!(p.last.split && !p.last.address_stall);
    }
    #[test]
    fn counter_branch_cost_depends_on_the_decision_before_decrement() {
        let mut p = Pipeline::default();
        let b = Branch {
            target: Target::Relative(-4),
            condition: Condition::NonzeroCounter,
            link: false,
        };
        for (ctr, expected) in [(2, 2), (1, 1), (0, 2)] {
            let r = Registers {
                ctr,
                ..Default::default()
            };
            p.issue(&r, b, 4);
            assert_eq!(p.last.cycles, expected);
            assert_eq!(r.ctr, ctr);
        }
        p.issue(&Registers::default(), ReturnFromInterrupt, 2);
        assert_eq!(p.last.cycles, 3)
    }
    #[test]
    fn multiples_charge_one_plus_n_and_keep_the_final_destination() {
        let mut p = Pipeline::default();
        let r = Registers::default();
        p.issue(
            &r,
            Multiple {
                load: true,
                reg: 24,
                base: Imm(4096),
                offset: 12,
            },
            4,
        );
        assert_eq!(p.last.cycles, 9);
        assert_eq!(
            p.last.data,
            Some(DataAccess {
                address: 4108,
                bytes: 32,
                store: false
            })
        );
        p.issue(&r, mem(true, 31, Imm(0)), 4);
        assert_eq!(p.last.cycles, 2)
    }
    #[test]
    fn estimates_remain_within_the_published_multiply_and_divide_ranges() {
        let mut p = Pipeline::default();
        for (op, x, y, cycles) in [
            (Alu::Mul, 10, 0, 1),
            (Alu::Mul, 1, 256, 2),
            (Alu::MulHigh, 0, 0xffffffef, 1),
            (Alu::MulHighUnsigned, 0, 0xffffffef, 4),
            (Alu::DivUnsigned, u32::MAX, 1, 34),
            (Alu::Div, (-12i32) as u32, 12, 5),
            (Alu::Div, 1, 10, 5),
        ] {
            p.issue(
                &Registers::default(),
                Arithmetic {
                    op,
                    dst: 1,
                    left: Imm(x),
                    right: Imm(y),
                    record: false,
                    overflow: false,
                },
                4,
            );
            assert_eq!(p.last.cycles, cycles)
        }
    }
}
