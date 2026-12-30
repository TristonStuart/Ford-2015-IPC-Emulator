//! Integer results and XER effects. Carry is the unsigned carry out.
//! Signed overflow is independent and the summary bit is sticky.
use crate::{Registers, StepError, decode::Alu};
impl Registers {
    #[inline]
    fn add_with_carry(&mut self, x: u32, y: u32, carry: u32) -> u32 {
        let sum = u64::from(x) + u64::from(y) + u64::from(carry);
        self.set_carry(sum >> 32 != 0);
        sum as u32
    }
    // Operand selection, the ALU and the destination writeback stay in
    // the same host call frame on the measured Apple Silicon build.
    #[inline(always)]
    pub(crate) fn calculate(
        &mut self,
        op: Alu,
        x: u32,
        y: u32,
        oe: bool,
    ) -> Result<u32, StepError> {
        use Alu::*;
        let carry = u32::from(self.xer & Self::CARRY != 0);
        let value = match op {
            Add => x.wrapping_add(y),
            AddWithCarry => self.add_with_carry(x, y, 0),
            AddExtended => self.add_with_carry(x, y, carry),
            SubExtended => self.add_with_carry(!x, y, carry),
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
        };
        if oe {
            let a = x as i32 as i64;
            let b = y as i32 as i64;
            let exact = match op {
                Add | AddWithCarry => a + b,
                AddExtended => a + b + i64::from(carry),
                SubExtended => b - a + i64::from(carry) - 1,
                ReverseSub | SubFromWithCarry => b - a,
                Mul => a * b,
                // Undefined quotients have already returned the model
                // stop above. Every accepted quotient fits by definition.
                Div | DivUnsigned => 0,
                _ => unreachable!("only XO arithmetic can request signed overflow"),
            };
            self.record_overflow(i32::try_from(exact).is_err())
        }
        Ok(value)
    }
}
