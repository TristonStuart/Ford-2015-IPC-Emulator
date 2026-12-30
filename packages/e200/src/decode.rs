//! Decode VLE instructions to a small set of operations. No address whitelist.
//! Fields use architectural register numbers. An immediate zero is distinct
//! from a reference to r0, including in load/store addressing modes.
use crate::Width::{self, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    Reg(u8),
    Imm(u32),
}
use Operand::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alu {
    Add,
    AddExtended,
    SubExtended,
    AddWithCarry,
    Sub,
    ReverseSub,
    SubFromWithCarry,
    Mul,
    MulHigh,
    MulHighUnsigned,
    Div,
    DivUnsigned,
    And,
    Or,
    Xor,
    AndNot,
    OrNot,
    Nor,
    Nand,
    Equivalent,
    Shl,
    Shr,
    ShrSigned,
    Rotate,
    CountZeros,
    ExtendByte,
    ExtendHalf,
}
use Alu::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    Lr,
    Ctr,
    Msr,
    Cr,
    Xer,
    Srr0,
    Srr1,
    Csrr0,
    Csrr1,
    Dear,
    Esr,
    Mcsr,
    Ivpr,
    Sprg0,
    Sprg1,
    Pid,
    Pir,
    Pvr,
    Svr,
    Dsrr0,
    Dsrr1,
    Hid0,
    Hid1,
    Bucsr,
    Mmucfg,
    L1cfg,
    Absent(u16),
    Debug(u16),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Relative(i32),
    Link,
    Counter,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Always,
    NonzeroCounter,
    ZeroCounter,
    Flag { bit: u8, set: bool },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Nop,
    Synchronize,
    Illegal,
    SystemCall,
    TrapWord {
        options: u8,
        left: u8,
        right: u8,
    },
    Arithmetic {
        op: Alu,
        dst: u8,
        left: Operand,
        right: Operand,
        record: bool,
        overflow: bool,
    },
    Compare {
        field: u8,
        left: u8,
        right: Operand,
        signed: bool,
        half: bool,
    },
    Test {
        src: u8,
        mask: u32,
    },
    Branch {
        target: Target,
        condition: Condition,
        link: bool,
    },
    ReturnFromInterrupt,
    ReturnFromCritical,
    Reservation {
        load: bool,
        reg: u8,
        base: Operand,
        index: u8,
    },
    ReturnFromDebug,
    Transfer {
        load: bool,
        reg: u8,
        base: Operand,
        offset: Operand,
        width: Width,
        signed: bool,
        update: bool,
        reverse: bool,
    },
    Multiple {
        load: bool,
        reg: u8,
        base: Operand,
        offset: u32,
    },
    RotateMask {
        dst: u8,
        src: u8,
        shift: u8,
        mask: u32,
        insert: bool,
    },
    Select {
        dst: u8,
        bit: u8,
        yes: Operand,
        no: u8,
    },
    ReadSpecial(u8, Special),
    WriteSpecial(Special, u8),
    SetInterrupts(bool),
    WriteCondition {
        fields: u8,
        src: u8,
    },
    ConditionBit {
        op: Alu,
        dst: u8,
        left: u8,
        right: u8,
    },
    MoveXer(u8),
    MoveField {
        dst: u8,
        src: u8,
    },
}
use Instruction::*;

pub const fn is_long(first: u16) -> bool {
    first & 0x9000 == 0x1000
}
fn compact(x: u8) -> u8 {
    if x < 8 { x } else { x + 16 }
}
fn base(a: u8) -> Operand {
    if a == 0 { Imm(0) } else { Reg(a) }
}
fn arithmetic(op: Alu, dst: u8, left: Operand, right: Operand, record: bool) -> Instruction {
    Arithmetic {
        op,
        dst,
        left,
        right,
        record,
        overflow: false,
    }
}
fn unsigned_load(dst: u8, value: u32) -> Instruction {
    arithmetic(Or, dst, Imm(value), Imm(0), false)
}
fn compare(field: u8, left: u8, right: Operand, signed: bool) -> Instruction {
    Compare {
        field,
        left,
        right,
        signed,
        half: false,
    }
}
fn compare_half(field: u8, left: u8, right: Operand, signed: bool) -> Instruction {
    Compare {
        field,
        left,
        right,
        signed,
        half: true,
    }
}
fn branch(displacement: i32, condition: Condition, link: bool) -> Instruction {
    Branch {
        target: Target::Relative(displacement),
        condition,
        link,
    }
}
fn flag(bit: u8, set: bool) -> Condition {
    Condition::Flag { bit, set }
}
fn size(x: u8) -> Option<Width> {
    match x {
        0 => Some(Byte),
        1 => Some(Half),
        2 => Some(Word),
        _ => None,
    }
}
fn transfer(
    load: bool,
    reg: u8,
    base: Operand,
    offset: Operand,
    width: Width,
    signed: bool,
    update: bool,
) -> Option<Instruction> {
    if update && (base == Imm(0) || load && base == Reg(reg)) {
        return None;
    }
    Some(Transfer {
        load,
        reg,
        base,
        offset,
        width,
        signed,
        update,
        reverse: false,
    })
}

pub fn short(w: u16) -> Option<Instruction> {
    if is_long(w) {
        return None;
    }
    let hi = (w >> 8) as u8;
    let x = compact((w & 15) as u8);
    let y = compact(((w >> 4) & 15) as u8);
    let i = u32::from((w >> 4) & 31);
    let pair = |op| arithmetic(op, x, Reg(x), Reg(y), false);
    let imm = |op, rhs| arithmetic(op, x, Reg(x), Imm(rhs), false);
    let unary = |op| arithmetic(op, x, Reg(x), Imm(0), false);
    Some(match w {
        0 => Illegal,
        1 => Synchronize,
        2 => SystemCall,
        4..=7 => Branch {
            target: if w < 6 { Target::Link } else { Target::Counter },
            condition: Condition::Always,
            link: w & 1 != 0,
        },
        8 => ReturnFromInterrupt,
        9 => ReturnFromCritical,
        10 => ReturnFromDebug,
        0x20..=0x2f => imm(Nor, 0),
        0x30..=0x3f => imm(ReverseSub, 0),
        0x80..=0x8f => ReadSpecial(x, Special::Lr),
        0x90..=0x9f => WriteSpecial(Special::Lr, x),
        0xa0..=0xaf => ReadSpecial(x, Special::Ctr),
        0xb0..=0xbf => WriteSpecial(Special::Ctr, x),
        0xc0..=0xcf => imm(And, 255),
        0xd0..=0xdf => unary(ExtendByte),
        0xe0..=0xef => imm(And, 65535),
        0xf0..=0xff => unary(ExtendHalf),
        0x100..=0x1ff => arithmetic(Or, x, Reg(y), Imm(0), false),
        0x200..=0x2ff => arithmetic(Or, 8 + (w & 15) as u8, Reg(y), Imm(0), false),
        0x300..=0x3ff => arithmetic(Or, x, Reg(8 + ((w >> 4) & 15) as u8), Imm(0), false),
        0x400..=0x4ff => pair(Add),
        0x500..=0x5ff => pair(Mul),
        0x600..=0x6ff => pair(Sub),
        0x700..=0x7ff => pair(ReverseSub),
        0xc00..=0xdff => compare(0, x, Reg(y), hi == 12),
        0xe00..=0xfff => compare_half(0, x, Reg(y), hi == 14),
        0x2000..=0x21ff => imm(Add, i + 1),
        0x2200..=0x23ff => compare(0, x, Imm(i + 1), false),
        0x2400..=0x27ff => arithmetic(Sub, x, Reg(x), Imm(i + 1), w & 0x200 != 0),
        0x2a00..=0x2bff => compare(0, x, Imm(i), true),
        0x2c00..=0x2dff => unsigned_load(x, u32::MAX.wrapping_shr(32 - i)),
        0x2e00..=0x2fff => imm(And, i),
        0x4000..=0x40ff => pair(Shr),
        0x4100..=0x41ff => pair(ShrSigned),
        0x4200..=0x42ff => pair(Shl),
        0x4400 => Nop,
        0x4401..=0x44ff => pair(Or),
        0x4500..=0x45ff => pair(AndNot),
        0x4600..=0x47ff => arithmetic(And, x, Reg(x), Reg(y), hi == 0x47),
        0x4800..=0x4fff => unsigned_load(x, u32::from(w >> 4 & 127)),
        0x6000..=0x61ff => imm(And, !(0x80000000 >> i)),
        0x6200..=0x63ff => unsigned_load(x, 0x80000000 >> i),
        0x6400..=0x65ff => imm(Or, 0x80000000 >> i),
        0x6600..=0x67ff => Test {
            src: x,
            mask: 0x80000000 >> i,
        },
        0x6800..=0x69ff => imm(Shr, i),
        0x6a00..=0x6bff => imm(ShrSigned, i),
        0x6c00..=0x6dff => imm(Shl, i),
        0x8000..=0xdfff => {
            let width = size((hi - 128) >> 5)?;
            return transfer(
                hi & 16 == 0,
                y,
                Reg(x),
                Imm(u32::from(hi & 15) * width as u32),
                width,
                false,
                false,
            );
        }
        0xe000..=0xe7ff => branch(i32::from(w as i8) * 2, flag(hi & 3, hi & 4 != 0), false),
        0xe800..=0xe9ff => branch(i32::from(w as i8) * 2, Condition::Always, hi & 1 != 0),
        _ => return None,
    })
}

// SCI8 selects one byte lane. The fill flag extends to all other lanes.
fn scaled(w: u32) -> u32 {
    let shift = 8 * (w >> 8 & 3);
    let fill = if w & 1024 != 0 { u32::MAX } else { 0 };
    (fill & !(255 << shift)) | ((w & 255) << shift)
}
fn split(high: u8, w: u32) -> u32 {
    (u32::from(high) << 11) | (w & 2047)
}
fn signed16(v: u32) -> u32 {
    v as i16 as u32
}
fn mask(start: u32, end: u32) -> u32 {
    let left = u32::MAX >> start;
    let right = u32::MAX << (31 - end);
    if start <= end {
        left & right
    } else {
        left | right
    }
}

/// XO-form arithmetic has independent OE (signed overflow) and Rc
/// (CR0 update) bits. Unary and extended forms require a zero RB field.
fn xo(code: u32, dst: u8, left: u8, b: u8) -> Option<Instruction> {
    let (op, right) = match code & 0x3fe {
        0x010 => (SubFromWithCarry, Reg(b)),
        0x014 => (AddWithCarry, Reg(b)),
        0x050 => (ReverseSub, Reg(b)),
        0x0d0 if b == 0 => (ReverseSub, Imm(0)),
        0x110 => (SubExtended, Reg(b)),
        0x114 => (AddExtended, Reg(b)),
        0x190 if b == 0 => (SubExtended, Imm(0)),
        0x194 if b == 0 => (AddExtended, Imm(0)),
        0x1d0 if b == 0 => (SubExtended, Imm(u32::MAX)),
        0x1d4 if b == 0 => (AddExtended, Imm(u32::MAX)),
        0x1d6 => (Mul, Reg(b)),
        0x214 => (Add, Reg(b)),
        0x396 => (DivUnsigned, Reg(b)),
        0x3d6 => (Div, Reg(b)),
        _ => return None,
    };
    Some(Arithmetic {
        op,
        dst,
        left: Reg(left),
        right,
        record: code & 1 != 0,
        overflow: code & 0x400 != 0,
    })
}
pub fn long(w: u32) -> Option<Instruction> {
    if !is_long((w >> 16) as u16) {
        return None;
    }
    let primary = w >> 26;
    let t = (w >> 21 & 31) as u8;
    let a = (w >> 16 & 31) as u8;
    let b = (w >> 11 & 31) as u8;
    let l = w & 2047;
    let rc = w & 1 != 0;
    let dform =
        |load, width, signed| transfer(load, t, base(a), Imm(signed16(w)), width, signed, false);
    Some(match primary {
        6 => {
            if w == 0x1800d000 {
                return Some(Nop);
            }
            let code = w >> 8 & 255;
            let off = w as i8 as u32;
            if let 0..=2 | 4..=6 = code {
                return transfer(
                    code < 4,
                    t,
                    base(a),
                    Imm(off),
                    size((code & 3) as u8)?,
                    false,
                    true,
                );
            }
            if code == 3 {
                return transfer(true, t, base(a), Imm(off), Half, true, true);
            }
            if code == 8 || code == 9 {
                return Some(Multiple {
                    load: code == 8,
                    reg: t,
                    base: base(a),
                    offset: off,
                });
            }
            let imm = Imm(scaled(w));
            match b {
                16 | 17 => arithmetic(Add, t, Reg(a), imm, b == 17),
                18 | 19 => arithmetic(AddWithCarry, t, Reg(a), imm, b == 19),
                20 => arithmetic(Mul, t, Reg(a), imm, false),
                21 if t < 8 => compare(t & 3, a, imm, t & 4 == 0),
                22 | 23 => arithmetic(SubFromWithCarry, t, Reg(a), imm, b == 23),
                24 | 25 => arithmetic(And, a, Reg(t), imm, b == 25),
                26 | 27 => arithmetic(Or, a, Reg(t), imm, b == 27),
                28 | 29 => arithmetic(Xor, a, Reg(t), imm, b == 29),
                _ => return None,
            }
        }
        7 => arithmetic(Add, t, Reg(a), Imm(signed16(w)), false),
        12 => return dform(true, Byte, false),
        13 => return dform(false, Byte, false),
        14 => return dform(true, Half, true),
        20 => return dform(true, Word, false),
        21 => return dform(false, Word, false),
        22 => return dform(true, Half, false),
        23 => return dform(false, Half, false),
        28 => {
            let raw = split(t, w);
            let high = split(a, w);
            match b {
                0..=15 => unsigned_load(
                    t,
                    ((((u32::from(b) << 16) | high) << 12) as i32 >> 12) as u32,
                ),
                17 => arithmetic(Add, a, Reg(a), Imm(signed16(raw)), true),
                18 => arithmetic(Add, a, Reg(a), Imm(raw << 16), false),
                19 => compare(0, a, Imm(signed16(raw)), true),
                20 => arithmetic(Mul, a, Reg(a), Imm(signed16(raw)), true),
                21 => compare(0, a, Imm(raw), false),
                22 | 23 => compare_half(0, a, Imm(raw), b == 22),
                24 | 26 => arithmetic(
                    Or,
                    t,
                    Reg(t),
                    Imm(if b == 26 { high << 16 } else { high }),
                    false,
                ),
                25 | 29 => arithmetic(
                    And,
                    t,
                    Reg(t),
                    Imm(if b == 29 { high << 16 } else { high }),
                    true,
                ),
                28 => unsigned_load(t, high << 16),
                _ => return None,
            }
        }
        29 => RotateMask {
            dst: a,
            src: t,
            shift: b,
            mask: mask(w >> 6 & 31, w >> 1 & 31),
            insert: !rc,
        },
        30 if w & 0x2000000 == 0 => branch((((w & !1) << 7) as i32) >> 7, Condition::Always, rc),
        30 if t == 16 => branch((w & !1) as i16 as i32, flag(a & 15, a & 16 != 0), rc),
        30 if t == 17 => branch(
            (w & !1) as i16 as i32,
            if a & 16 == 0 {
                Condition::NonzeroCounter
            } else {
                Condition::ZeroCounter
            },
            rc,
        ),
        31 => {
            if let Some(op) = xo(l, t, a, b) {
                return Some(op);
            }
            let tri = |op| arithmetic(op, t, Reg(a), Reg(b), rc);
            let logic = |op| arithmetic(op, a, Reg(t), Reg(b), rc);
            let unary = |op| arithmetic(op, a, Reg(t), Imm(0), rc);
            match l {
                0x028 | 0x12d => Reservation {
                    load: l == 0x028,
                    reg: t,
                    base: base(a),
                    index: b,
                },
                0x400 if t & 3 == 0 && a == 0 && b == 0 => MoveXer(t >> 2),
                0x42c | 0x52c | 0x62c | 0x72c => Transfer {
                    load: l & 0x100 == 0,
                    reg: t,
                    base: base(a),
                    offset: Reg(b),
                    width: if l & 0x200 == 0 { Word } else { Half },
                    signed: false,
                    update: false,
                    reverse: true,
                },
                0x008 => TrapWord {
                    options: t,
                    left: a,
                    right: b,
                },
                0x96 | 0x97 => tri(MulHigh),
                0x16 | 0x17 => tri(MulHighUnsigned),
                0x38 | 0x39 => logic(And),
                0x78 | 0x79 => logic(AndNot),
                0xf8 | 0xf9 => logic(Nor),
                0x238 | 0x239 => logic(Equivalent),
                0x3b8 | 0x3b9 => logic(Nand),
                0x378 | 0x379 => logic(Or),
                0x338 | 0x339 => logic(OrNot),
                0x278 | 0x279 => logic(Xor),
                0x30 | 0x31 => logic(Shl),
                0x630 | 0x631 => logic(ShrSigned),
                0x430 | 0x431 => logic(Shr),
                0x230 | 0x231 => logic(Rotate),
                0x270 | 0x271 => arithmetic(Rotate, a, Reg(t), Imm(b.into()), rc),
                0x670 | 0x671 | 0x70 | 0x71 | 0x470 | 0x471 => {
                    let op = match l & !1 {
                        0x670 => ShrSigned,
                        0x70 => Shl,
                        _ => Shr,
                    };
                    arithmetic(op, a, Reg(t), Imm(b.into()), rc)
                }
                0x34 | 0x35 if b == 0 => unary(CountZeros),
                0x734 | 0x735 if b == 0 => unary(ExtendHalf),
                0x774 | 0x775 if b == 0 => unary(ExtendByte),
                0xae | 0xee | 0x2ae | 0x2ee | 0x22e | 0x26e | 0x2e | 0x6e | 0x1ae | 0x1ee
                | 0x32e | 0x36e | 0x12e | 0x16e => {
                    let signed = matches!(l, 0x2ae | 0x2ee);
                    let width = match l & !0x40 {
                        0xae | 0x1ae => Byte,
                        0x2e | 0x12e => Word,
                        _ => Half,
                    };
                    return transfer(
                        l & 0x100 == 0,
                        t,
                        base(a),
                        Reg(b),
                        width,
                        signed,
                        l & 0x40 != 0,
                    );
                }
                _ if l & 63 == 0x1e => Select {
                    dst: t,
                    bit: (l >> 6) as u8,
                    yes: base(a),
                    no: b,
                },
                0x20 if t & 3 == 0 && a & 3 == 0 && b == 0 => MoveField {
                    dst: t >> 2,
                    src: a >> 2,
                },
                0x42 | 0x102 | 0x182 | 0x1c2 | 0x202 | 0x242 | 0x342 | 0x382 => ConditionBit {
                    dst: t,
                    left: a,
                    right: b,
                    op: match l {
                        0x42 => Nor,
                        0x102 => AndNot,
                        0x182 => Xor,
                        0x1c2 => Nand,
                        0x202 => And,
                        0x242 => Equivalent,
                        0x342 => OrNot,
                        _ => Or,
                    },
                },
                0 | 64 if t & 3 == 0 => compare(t >> 2, a, Reg(b), l == 0),
                0x1c | 0x5c if t & 3 == 0 => compare_half(t >> 2, a, Reg(b), l == 0x1c),
                0x2a6 | 0x3a6 => {
                    let which = Special::from_spr(a as u16 + b as u16 * 32);
                    if l == 0x2a6 {
                        ReadSpecial(t, which)
                    } else {
                        WriteSpecial(which, t)
                    }
                }
                0x120 => WriteCondition {
                    fields: (w >> 12) as u8,
                    src: t,
                },
                0x146 => SetInterrupts(b & 16 != 0),
                0x124 => WriteSpecial(Special::Msr, t),
                0x26 => ReadSpecial(t, Special::Cr),
                0xa6 => ReadSpecial(t, Special::Msr),
                0x4ac if w == 0x7c0004ac => Synchronize,
                // e200z0RM 3.4. All MO values select the same barrier.
                0x6ac if a == 0 && b == 0 => Synchronize,
                _ => return None,
            }
        }
        _ => return None,
    })
}
