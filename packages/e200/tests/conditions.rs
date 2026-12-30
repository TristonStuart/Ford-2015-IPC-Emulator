//! Synthetic instructions, with expected bit values computed separately
//! from the decoder. The architectural CR numbers run from MSB to LSB.
use e200::{Bus, Processor, Registers, Width};
mod support;
use support::{Ram, run};

fn word(code: u32, t: u32, a: u32, b: u32) -> u32 {
    (31 << 26) | (t << 21) | (a << 16) | (b << 11) | code
}

#[test]
fn condition_bit_instructions_change_only_the_destination_bit() {
    // The four-bit truth tables are ordered 11,10,01,00.
    for (code, truth) in [
        (0x042, 0b0001u32),
        (0x102, 0b0100),
        (0x182, 0b0110),
        (0x1c2, 0b0111),
        (0x202, 0b1000),
        (0x242, 0b1001),
        (0x342, 0b1101),
        (0x382, 0b1110),
    ] {
        for pair in 0..4 {
            for dst in 0..32 {
                let mut c = Processor::new(0);
                let old = (0x396c0004 & !0xc0000000) | (pair << 30);
                c.regs.cr = old;
                run(&mut c, word(code, dst, 0, 1));
                let flag = (truth >> pair) & 1;
                let mask = 1u32 << (31 - dst);
                assert_eq!(
                    c.regs.cr,
                    (old & !mask) | flag << (31 - dst),
                    "op {code:x}, pair {pair}, dst {dst}"
                );
            }
        }
    }
}
#[test]
fn moving_a_condition_field_preserves_the_other_seven() {
    let original = 0x12345678;
    for dst in 0..8 {
        for src in 0..8 {
            let mut c = Processor::new(0);
            c.regs.cr = original;
            run(&mut c, word(0x20, dst * 4, src * 4, 0));
            let shift = 28 - 4 * dst;
            assert_eq!(
                c.regs.cr,
                (original & !(15 << shift)) | ((src + 1) << shift)
            );
        }
    }
}

#[test]
fn conditional_branch_tests_all_sixteen_bits_and_links_on_fallthrough() {
    for bit in 0..16 {
        for set in [false, true] {
            for expected in [false, true] {
                let mut c = Processor::new(16);
                c.regs.cr = u32::from(set) << (31 - bit);
                let bc = 0x7a000000 | u32::from(expected) << 20 | bit << 16 | 0xfff9;
                run(&mut c, bc);
                assert_eq!(c.regs.pc, if set == expected { 8 } else { 20 });
                assert_eq!(c.regs.lr, 20);
            }
        }
    }
}

#[test]
fn ctr_decrements_wraps_and_supports_both_zero_and_nonzero() {
    for count in [0u32, 1, 2] {
        for (base, zero) in [(0x7a200000, false), (0x7a300000, true)] {
            let mut c = Processor::new(16);
            c.regs.ctr = count;
            run(&mut c, base | 9);
            assert_eq!(c.regs.lr, 20);
            assert_eq!(c.regs.ctr, count.wrapping_sub(1));
            assert_eq!(c.regs.pc, if (count == 1) == zero { 24 } else { 20 });
        }
    }
}
#[test]
fn halfword_compares_ignore_high_halves_and_copy_xer_summary_overflow() {
    let mut c = Processor::new(0);
    c.regs.gpr[3] = 0x0000ffff;
    c.regs.gpr[4] = 0xfefe0001;
    c.regs.xer = 0x80000000;
    run(&mut c, 0x0e43);
    assert_eq!(c.regs.cr, 0x90000000);
    run(&mut c, 0x0f43);
    assert_eq!(c.regs.cr, 0x50000000);
    run(&mut c, word(0x1c, 7 * 4, 3, 4));
    run(&mut c, word(0x5c, 6 * 4, 3, 4));
    assert_eq!(c.regs.cr, 0x50000059);
    run(&mut c, 0x7003b000 | (31 << 21) | 0x7ff);
    assert_eq!(c.regs.cr, 0x30000059);
    run(&mut c, 0x7003b801);
    assert_eq!(c.regs.cr, 0x50000059);
    run(&mut c, word(0, 8, 3, 4));
    run(&mut c, word(64, 16, 3, 4));
    assert_eq!(c.regs.cr, 0x50509059)
}
#[test]
fn select_can_target_any_cr_bit_and_ra_zero_contributes_zero() {
    for n in 0..32 {
        let mut c = Processor::new(0);
        c.regs.cr = 1 << (31 - n);
        c.regs.gpr[0] = 99;
        c.regs.gpr[4] = 88;
        let sel = word(0x1e | (n << 6), 5, 0, 4);
        run(&mut c, sel);
        assert_eq!(c.regs.gpr[5], 0);
        c.regs.cr = 0;
        run(&mut c, sel);
        assert_eq!(c.regs.gpr[5], 88)
    }
}
#[test]
fn scaled_add_and_subtract_update_carry_and_only_record_when_requested() {
    let mut c = Processor::new(0);
    c.regs.gpr[3] = u32::MAX;
    c.regs.cr = 0x12345678;
    run(&mut c, 0x18839001);
    assert_eq!(
        (c.regs.gpr[4], c.regs.cr, c.regs.xer),
        (0, 0x12345678, Registers::CARRY)
    );
    run(&mut c, 0x18839801);
    assert_eq!(
        (c.regs.gpr[4], c.regs.cr, c.regs.xer),
        (0, 0x22345678, Registers::CARRY)
    );
    run(&mut c, 0x1883b801);
    assert_eq!((c.regs.gpr[4], c.regs.cr, c.regs.xer), (2, 0x42345678, 0));
    run(&mut c, 0x1864ecff);
    assert_eq!((c.regs.gpr[4], c.regs.cr), (0, 0x22345678))
}
#[test]
fn rotate_and_boolean_word_forms_record_results() {
    let mut c = Processor::new(0);
    c.regs.gpr[3] = 0x40000001;
    c.regs.gpr[4] = 33;
    run(&mut c, word(0x271, 3, 5, 1));
    assert_eq!((c.regs.gpr[5], c.regs.cr), (0x80000002, 0x80000000));
    run(&mut c, word(0x231, 3, 6, 4));
    assert_eq!(c.regs.gpr[6], 0x80000002);
    run(&mut c, word(0x238, 3, 5, 4));
    assert_eq!(c.regs.gpr[5], !(0x40000001 ^ 33));
    run(&mut c, word(0x3b8, 3, 5, 4));
    assert_eq!(c.regs.gpr[5], !1)
}

#[test]
fn signed_halfword_update_forms_extend_data_and_store_the_effective_address() {
    let mut m = Ram([0; 64]);
    m.write(0, Width::Word, 0x18830303).unwrap();
    m.write(4, Width::Word, word(0x2ee, 5, 3, 6)).unwrap();
    m.write(19, Width::Half, 0xff81).unwrap();
    m.write(21, Width::Half, 0x8000).unwrap();
    let mut cpu = Processor::new(0);
    cpu.regs.gpr[3] = 16;
    cpu.regs.gpr[6] = 2;
    cpu.step(&mut m).unwrap();
    assert_eq!((cpu.regs.gpr[3], cpu.regs.gpr[4]), (19, 0xffffff81));
    cpu.step(&mut m).unwrap();
    assert_eq!((cpu.regs.gpr[3], cpu.regs.gpr[5]), (21, 0xffff8000))
}
