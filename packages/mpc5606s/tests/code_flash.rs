//! Synthetic byte patterns and bus operations against volatile test
//! objects. These tests have no transport, file or board dependencies.
use e200::{Access, FaultKind, Width::*};
use mpc5606s::{
    CODE_FLASH_SIZE, Coverage,
    FlashBank::{self, Code0, Code1, Data},
    FlashPhase, Peripherals, ReadBuffers, ResetCause,
};
use std::sync::Arc;
const PROG: u64 = 1408;
const PFCR0: u32 = 0xc3f8_801c;
const MIR: u32 = 0xfff4_001f;

fn write(m: &mut Peripherals, a: u32, value: u32) {
    m.write(a, Word, value, 0).unwrap()
}
fn with_masks(m: &mut Peripherals, bank: FlashBank, primary: u32, secondary: u32) {
    let b = bank.control();
    for (offset, value) in [
        (4, 0xa1a1_1111),
        (4, primary),
        (12, 0xc3c3_3333),
        (12, secondary),
    ] {
        write(m, b + offset, value);
    }
}
fn stage(m: &mut Peripherals, bank: FlashBank, a: u32) {
    write(m, bank.control(), 16);
    write(m, a, 0x0f01_4020);
    write(m, a + 4, 0xff00_2201);
}
fn blank() -> Peripherals {
    Peripherals::new(Coverage::Strict)
}

#[test]
fn each_sector_erases_only_its_documented_absolute_range_at_its_deadline() {
    let image: Arc<[u8]> = vec![0x28; CODE_FLASH_SIZE].into();
    for (bank, starts, selectors, expected) in [
        (
            Code0,
            &[0, 32, 48, 64, 96, 128, 256, 384, 512][..],
            &[0, 1, 2, 3, 4, 5, 16, 17][..],
            0x3003f,
        ),
        (
            Code1,
            &[512, 640, 768, 896, 1024][..],
            &[0, 1, 16, 17][..],
            0x30003,
        ),
    ] {
        for (span, bit) in starts.windows(2).zip(selectors) {
            let (start, end) = (span[0] * 1024, span[1] * 1024);
            let mut m = blank();
            assert!(m.initialize_code_flash(image.clone()));
            let ctrl = bank.control();
            with_masks(&mut m, bank, 0, 0);
            write(&mut m, ctrl + 16, u32::MAX);
            assert_eq!(m.peek(ctrl + 16, Word), Some(expected));
            write(&mut m, ctrl, 4);
            write(&mut m, ctrl + 16, 1 << bit);
            write(&mut m, start as u32, 0);
            write(&mut m, ctrl, 5);
            let deadline = match span[1] - span[0] {
                16 => 300,
                32 => 400,
                128 => 800,
                _ => unreachable!(),
            } * 64_000;
            assert_eq!(m.flash_due(), Some(deadline));
            m.advance(deadline - 1);
            assert_eq!(m.code_flash(), image.as_ref());
            m.advance(deadline);
            assert_eq!(m.flash_phase(bank), FlashPhase::Idle);
            assert_eq!(m.flash_activity(bank).erased_sectors, 1);
            assert_eq!(m.flash_activity(bank).last_change, Some(deadline));
            let code = m.code_flash();
            assert!(code[..start].iter().all(|&b| b == 0x28));
            assert!(code[start..end].iter().all(|&b| b == 0xff));
            assert!(code[end..].iter().all(|&b| b == 0x28));
            assert_eq!(image[start], 0x28);
        }
    }
}

#[test]
fn a_command_cannot_change_a_protected_sector_or_cross_the_end_of_an_array() {
    for (bank, a, bit) in [
        (Code0, 0x7fff8, 17),
        (Code1, 0x80000, 0),
        (Code1, 0xffff8, 17),
    ] {
        for (l, s) in [(1 << bit, 0), (0, 1 << bit), (0, 0)] {
            let mut m = blank();
            with_masks(&mut m, bank, l, s);
            assert_eq!(
                m.write(a, Word, 0, 0).unwrap_err().kind,
                FaultKind::TransferError
            );
            write(&mut m, bank.control(), 16);
            assert_eq!(
                m.write(a, Half, 1, 0).unwrap_err().kind,
                FaultKind::TransferError
            );
            assert_eq!(
                m.write(a + 1, Word, 1, 0).unwrap_err().kind,
                FaultKind::TransferError
            );
            stage(&mut m, bank, a);
            assert!(!m.initialize_code_flash(vec![1; CODE_FLASH_SIZE].into()));
            write(&mut m, bank.control(), 17);
            let mut fork = m.clone();
            m.advance(PROG);
            let ok = l | s == 0;
            assert_eq!(
                m.peek(a, Word),
                Some(if ok { 0x0f01_4020 } else { u32::MAX })
            );
            assert_eq!(
                m.peek(a + 4, Word),
                Some(if ok { 0xff00_2201 } else { u32::MAX })
            );
            assert_eq!(m.flash_activity(bank).protected, u64::from(!ok));
            fork.reset_at(ResetCause::Host, PROG - 1);
            fork.advance(PROG);
            assert_eq!(fork.peek(a, Word), Some(u32::MAX));
            assert_eq!(fork.flash_activity(bank).interrupted, 1);
            m.reset_at(ResetCause::Host, PROG);
            assert_eq!(m.peek(bank.control() + 4, Word), Some(0x0013ffff));
            assert_eq!(
                m.peek(a, Word),
                Some(if ok { 0x0f01_4020 } else { u32::MAX })
            );
        }
    }
    assert_eq!(blank().peek(0xfffff, Half), None);
    assert!(!blank().initialize_code_flash(vec![1; 8].into()));
}

#[test]
fn demand_buffers_drop_only_the_busy_bank_and_real_accesses_observe_the_bridge() {
    for (bank, a, other) in [(Code0, 0, 0x80000), (Code1, 0x80000, 0)] {
        for (policy, flag) in [
            (0, 0),
            (0x18080, 0),
            (0x18000, 0x40),
            (0x10080, 0),
            (0x10000, 0x80),
        ] {
            let mut m = blank();
            let mut tags = ReadBuffers::default();
            tags.configure([1, 1]);
            for addr in [a, other, 0x800000] {
                assert_eq!(tags.access(addr, true), Some((false, 0)));
            }
            with_masks(&mut m, bank, 0, 0);
            write(&mut m, PFCR0, policy);
            stage(&mut m, bank, a);
            m.sync_flash_buffers(&mut tags);
            assert_eq!(tags.access(a, true), Some((true, 0)));
            write(&mut m, bank.control(), 17);
            m.sync_flash_buffers(&mut tags);
            assert_eq!(tags.access(other, true), Some((true, 0)));
            assert_eq!(tags.access(0x800000, true), Some((true, 0)));
            assert_eq!(tags.access(a, true), Some((false, 0)));
            assert_eq!(m.peek(a, Word), Some(u32::MAX));
            assert_eq!(m.read(other, Word, 1), Ok(u32::MAX));
            assert_eq!(m.read(0x800000, Word, 1), Ok(u32::MAX));
            assert_eq!(m.fetch_flash(other, 1), Ok(u16::MAX));
            assert_eq!(m.flash_activity(bank).waits, 0);
            let issue = m.fetch_flash(a + 2, 2).unwrap_err();
            assert_eq!(
                (issue.address, issue.width, issue.access),
                (a + 2, Half, Access::Fetch)
            );
            let abort = matches!(policy, 0x10000 | 0x10080);
            let fault = if policy == 0 {
                FaultKind::TransferError
            } else {
                FaultKind::WaitState
            };
            assert_eq!(issue.kind, fault);
            assert_eq!(m.peek(MIR, Byte), Some(flag));
            m.write(MIR, Byte, 0xf0, 2).unwrap();
            assert_eq!(m.peek(MIR, Byte), Some(0));
            assert_eq!(m.flash_due(), Some(if abort { 3 } else { PROG }));
            m.advance(PROG);
            assert_eq!(
                m.fetch_flash(a, PROG),
                Ok(if abort { 0xffff } else { 0x0f01 })
            );
            assert_eq!(m.flash_activity(bank).interrupted, u64::from(abort));
        }
    }
}

#[test]
fn a_second_modify_does_not_claim_success_or_corrupt_the_live_command() {
    for (second, a) in [(Code1, 0x80000), (Data, 0x800000)] {
        let mut m = blank();
        with_masks(&mut m, Code0, 0, 0);
        with_masks(&mut m, second, 0, 0);
        stage(&mut m, Code0, 8);
        write(&mut m, Code0.control(), 17);
        stage(&mut m, second, a);
        let err = m.write(second.control(), Word, 17, 42).unwrap_err();
        assert_eq!(err.kind, FaultKind::UnsupportedRegister);
        assert_eq!(m.modifying_bank(), Some(Code0));
        assert_eq!(m.flash_phase(second), FlashPhase::Staged);
        m.advance(PROG);
        assert_eq!(m.peek(8, Word), Some(0x0f01_4020));
        assert_eq!(m.peek(a, Word), Some(u32::MAX));
        assert_eq!(m.modifying_bank(), None);
    }
}

#[test]
fn dma_resumes_the_original_code_read_at_completion() {
    use mpc5606s::Beat;
    let mut m = blank();
    with_masks(&mut m, Code1, 0, 0);
    stage(&mut m, Code1, 0x80000);
    write(&mut m, Code1.control(), 17);
    for (i, v) in [0x80000, 1, 1, 0, 0x40000000, 0x10001, 0, 0x10001]
        .into_iter()
        .enumerate()
    {
        write(&mut m, 0xfff45000 + 4 * i as u32, v);
    }
    m.advance(8);
    assert_eq!(m.poll_dma(8), None);
    m.advance(24);
    let expected = Some(Beat::Read {
        address: 0x80000,
        width: Byte,
    });
    assert_eq!(m.poll_dma(24), expected);
    let r = m.read(0x80000, Byte, 24);
    assert_eq!(r.unwrap_err().kind, FaultKind::WaitState);
    m.complete_dma(r).unwrap();
    assert_eq!(m.poll_dma(24), None);
    assert_eq!(m.deadline(), PROG);
    m.advance(PROG);
    assert_eq!(m.poll_dma(PROG), expected);
    let r = m.read(0x80000, Byte, PROG);
    m.complete_dma(r).unwrap();
    m.advance(PROG + 4);
    assert_eq!(
        m.poll_dma(PROG + 4),
        Some(Beat::Write {
            address: 0x40000000,
            width: Byte,
            value: 15
        })
    );
}

#[test]
fn program_suspend_is_a_readback_bit_only_on_all_arrays() {
    for (bank, a) in [(Code0, 0), (Code1, 0x80000), (Data, 0x800000)] {
        let mut m = blank();
        with_masks(&mut m, bank, 0, 0);
        stage(&mut m, bank, a);
        write(&mut m, bank.control(), 17);
        m.write(bank.control(), Word, 17 | 8, 40).unwrap();
        assert_eq!(m.peek(bank.control(), Word).unwrap() & 8, 8);
        assert_eq!(m.flash_phase(bank), FlashPhase::Programming);
        assert_eq!(m.flash_due(), Some(PROG));
        m.advance(PROG);
        assert_eq!(m.peek(a, Word), Some(0x0f014020));
        assert_eq!(m.flash_activity(bank).suspends, 0)
    }
}
