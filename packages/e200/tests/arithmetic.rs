//! Compare XER and CR effects with independently widened arithmetic.
use e200::{Bus, Processor, Registers, Width};
mod support;
use support::{Ram, run};
const CA: u32 = Registers::CARRY;
const OV: u32 = Registers::OVERFLOW;
const SO: u32 = Registers::SUMMARY_OVERFLOW;
fn rr(xo: u32, t: u32, a: u32, b: u32) -> u32 {
    0x7c000000 | xo | t << 21 | a << 16 | b << 11
}

#[test]
fn carry_borrow_signed_overflow_and_record_are_independent() {
    let edges = [
        0u32,
        1,
        2,
        0x7ffffffe,
        0x7fffffff,
        0x80000000,
        0x80000001,
        0xfffffffe,
        u32::MAX,
    ];
    for x in edges {
        for y in edges {
            for carry in [0u32, 1] {
                let a = x as i32 as i64;
                let b = y as i32 as i64;
                let cin = i64::from(carry);
                let unsigned_sum = u64::from(x) + u64::from(y);
                let preserve = carry != 0;
                let subtrahend = u64::from(x) + u64::from(1 - carry);
                let inputs = [
                    (0x214, a + b, preserve),
                    (0x050, b - a, preserve),
                    (0x014, a + b, unsigned_sum > u64::from(u32::MAX)),
                    (
                        0x114,
                        a + b + cin,
                        unsigned_sum + u64::from(carry) > u64::from(u32::MAX),
                    ),
                    (0x010, b - a, y >= x),
                    (0x110, b - a - 1 + cin, u64::from(y) >= subtrahend),
                    (0x1d6, a * b, preserve),
                ];
                for (op, exact, ca) in inputs {
                    for control in [0, 1, 0x400, 0x401] {
                        let mut cpu = Processor::new(0);
                        cpu.regs.cr = 0x4abcdef0;
                        cpu.regs.xer = 0x55 | carry << 29;
                        cpu.regs.gpr[4] = x;
                        cpu.regs.gpr[5] = y;
                        run(&mut cpu, rr(op | control, 6, 4, 5));
                        let overflow =
                            control & 0x400 != 0 && !(-2147483648..=2147483647).contains(&exact);
                        let result = exact as u32;
                        let xer =
                            0x55 | if ca { CA } else { 0 } | if overflow { OV | SO } else { 0 };
                        let condition = match result as i32 {
                            0 => 2,
                            1.. => 4,
                            _ => 8,
                        } | u32::from(overflow);
                        let cr = if control & 1 != 0 {
                            0x0abcdef0 | condition << 28
                        } else {
                            0x4abcdef0
                        };
                        assert_eq!(
                            (cpu.regs.gpr[6], cpu.regs.xer, cpu.regs.cr),
                            (result, xer, cr),
                            "xo={op:x}, flags={control:x}, x={x:x}, y={y:x}, carry={carry}"
                        )
                    }
                }
            }
        }
    }
}

#[test]
fn signed_overflow_sticks_in_so_across_good_results_until_mcrxr() {
    let mut c = Processor::new(0);
    c.regs.gpr[4] = 0x7fffffff;
    c.regs.gpr[5] = 1;
    c.regs.xer = 0x37;
    run(&mut c, rr(0x615, 6, 4, 5));
    assert_eq!((c.regs.xer, c.regs.cr), (OV | SO | 0x37, 0x90000000));
    run(&mut c, rr(0x215, 6, 5, 5));
    assert_eq!((c.regs.xer, c.regs.cr), (OV | SO | 0x37, 0x50000000));
    run(&mut c, rr(0x615, 6, 5, 5));
    assert_eq!((c.regs.xer, c.regs.cr), (SO | 0x37, 0x50000000));
    c.regs.xer |= CA;
    run(&mut c, rr(0x400, 20, 0, 0));
    assert_eq!((c.regs.xer, c.regs.cr), (0x37, 0x50000a00));
}

#[test]
fn add_and_subtract_zero_or_minus_one_honor_input_carry() {
    for x in [0u32, 1, 0x7fffffff, 0x80000000, u32::MAX] {
        for carry in [0u32, 1] {
            let a = i64::from(x);
            let k = i64::from(carry);
            for (op, expected) in [
                (0x194, a + k),
                (0x1d4, a + k - 1),
                (0x190, -a - 1 + k),
                (0x1d0, -a - 2 + k),
            ] {
                let mut c = Processor::new(0);
                c.regs.xer = carry << 29;
                c.regs.gpr[4] = x;
                run(&mut c, rr(op, 4, 4, 0));
                let ca = match op {
                    0x194 => x == u32::MAX && carry == 1,
                    0x1d4 => x > 0 || carry == 1,
                    0x190 => x == 0 && carry == 1,
                    _ => x != u32::MAX || carry == 1,
                };
                assert_eq!((c.regs.gpr[4], c.regs.xer & CA != 0), (expected as u32, ca))
            }
        }
    }
    let mut c = Processor::new(0);
    c.regs.gpr[5] = 0x80000000;
    run(&mut c, rr(0x4d1, 5, 5, 0));
    assert_eq!(
        (c.regs.gpr[5], c.regs.xer, c.regs.cr),
        (0x80000000, OV | SO, 0x90000000)
    )
}

#[test]
fn reversed_indexed_reads_and_writes_preserve_the_order_of_split_bus_lanes() {
    for n in 0..4 {
        let mut ram = Ram([0; 64]);
        let mut c = Processor::new(0);
        c.regs.gpr[3] = 32;
        c.regs.gpr[4] = n;
        c.regs.gpr[5] = 0x12345678;
        for (i, op) in [
            rr(0x52c, 5, 3, 4),
            rr(0x42c, 6, 3, 4),
            rr(0x72c, 5, 3, 4),
            rr(0x62c, 7, 3, 4),
        ]
        .into_iter()
        .enumerate()
        {
            ram.write(4 * i as u32, Width::Word, op).unwrap();
            c.step(&mut ram).unwrap();
            if i == 0 {
                assert_eq!(ram.read(32 + n, Width::Word).unwrap(), 0x78563412)
            }
        }
        assert_eq!(ram.read(32 + n, Width::Half).unwrap(), 0x7856);
        assert_eq!((c.regs.gpr[6], c.regs.gpr[7]), (0x12345678, 0x5678))
    }
}
