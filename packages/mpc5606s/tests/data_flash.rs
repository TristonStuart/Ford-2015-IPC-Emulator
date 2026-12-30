//! User-array tests use only synthetic bus cycles and blank virtual cells.
use e200::{FaultKind, Width::*};
use mpc5606s::{Coverage, DataFlashPhase as Phase, Peripherals, ResetCause};
const M: u32 = 0xc3f8_c000;
const PFCR1: u32 = 0xc3f8_8020;
const D: u32 = 0x0080_0000;
const PROG: u64 = 1408;
const ERASE: u64 = 19_200_000;
fn module() -> Peripherals {
    Peripherals::new(Coverage::Strict)
}
fn write(m: &mut Peripherals, a: u32, v: u32, time: u64) {
    m.write(a, Word, v, time).unwrap()
}
fn status(m: &Peripherals) -> u32 {
    m.peek(M, Word).unwrap() & 0x61f
}
fn controlled(primary: u32, secondary: u32) -> Peripherals {
    let mut m = module();
    for (a, v) in [
        (M + 4, 0xa1a1_1111),
        (M + 4, primary),
        (M + 12, 0xc3c3_3333),
        (M + 12, secondary),
    ] {
        write(&mut m, a, v, 0)
    }
    m
}
fn program(m: &mut Peripherals, address: u32, when: u64) {
    for (a, v) in [
        (M, 16),
        (address, 0xaaaabbbb),
        (address + 4, 0xccdd1122),
        (M, 17),
    ] {
        write(m, a, v, when)
    }
}
fn erase(m: &mut Peripherals, pattern: u32) {
    write(m, M, 4, 0);
    write(m, M + 16, pattern, 0);
    write(m, D, 0, 0);
    write(m, M, 5, 0);
}
#[test]
fn ordinary_stores_cannot_mutate_flash_and_both_sector_masks_matter() {
    let mut reset = module();
    assert_eq!(reset.peek(M, Word), Some(0x06600600));
    assert_eq!(reset.peek(M + 4, Word), Some(0x0013ffff));
    assert_eq!(reset.peek(M + 8, Word), Some(0x3f));
    assert_eq!(reset.peek(D + 65535, Byte), Some(255));
    assert_eq!(reset.peek(D + 65535, Half), None);
    assert_eq!(
        reset.write(D, Word, 0, 0).unwrap_err().kind,
        FaultKind::TransferError
    );
    write(&mut reset, M + 4, 0, 0);
    assert_eq!(reset.peek(M + 4, Word), Some(0x0013ffff));
    for mut m in [reset, controlled(1, 0), controlled(0, 1)] {
        program(&mut m, D, 0);
        assert_eq!(status(&m) & 0x400, 0);
        m.advance(PROG);
        assert_eq!(status(&m), 0x611);
        assert_eq!(m.peek(D, Word), Some(u32::MAX));
        assert_eq!(m.data_flash_activity().protected, 1);
        assert_eq!(m.data_flash_activity().programs, 0);
    }
}
#[test]
fn a_program_latches_one_doubleword_and_last_lane_wins_at_the_deadline() {
    let mut m = controlled(0, 0);
    write(&mut m, M, 16, 0);
    write(&mut m, M, 17, 1);
    assert_eq!(status(&m), 0x610); // EHV without the interlock
    write(&mut m, D + 0x48, 0x01020304, 4);
    write(&mut m, D + 0x240, 0x12345678, 5);
    write(&mut m, D + 0x44, 0x87654321, 6);
    write(&mut m, M + 4, 15, 7);
    assert_eq!(m.peek(M + 4, Word).unwrap() & 15, 0);
    assert_eq!(m.data_flash_phase(), Phase::Staged);
    write(&mut m, M, 17, 8);
    assert_eq!(m.data_flash_phase(), Phase::Programming);
    assert_eq!(m.deadline(), 8 + PROG);
    let mut snapshot = m.clone();
    m.advance(7 + PROG);
    assert_eq!(m.peek(D + 0x48, Word), Some(u32::MAX));
    m.advance(8 + PROG);
    assert_eq!(m.peek(D + 0x48, Word), Some(0x12345678));
    assert_eq!(m.peek(D + 0x4c, Word), Some(0x87654321));
    assert_eq!(m.peek(D + 0x49, Three), Some(0x345678));
    assert_eq!(m.peek(D + 0x240, Word), Some(u32::MAX));
    assert_eq!(m.data_flash_activity().last_change, Some(8 + PROG));
    assert_eq!(snapshot.peek(D + 0x48, Word), Some(u32::MAX));
    snapshot.reset_at(ResetCause::Software, 900);
    assert_eq!(snapshot.data_flash_activity().interrupted, 1);
    snapshot.advance(9999);
    assert_eq!(snapshot.peek(D + 0x48, Word), Some(u32::MAX));
    m.reset_at(ResetCause::Software, 1500);
    assert_eq!(m.peek(D + 0x48, Word), Some(0x12345678));
    assert_eq!(m.peek(M + 4, Word), Some(0x0013ffff));
}
#[test]
fn a_zero_cannot_be_programmed_back_to_one_and_the_failure_address_is_latched() {
    let mut m = controlled(0, 0);
    program(&mut m, D + 32, 0);
    m.advance(PROG);
    write(&mut m, M, 16, PROG);
    write(&mut m, D + 32, 0xf0f0f0f0, PROG);
    write(&mut m, M, 17, PROG);
    m.advance(2 * PROG);
    assert_eq!(status(&m), 0x411);
    assert_eq!(m.peek(D + 32, Word), Some(0xa0a0b0b0));
    assert_eq!(m.peek(D + 36, Word), Some(0xccdd1122));
    assert_eq!(m.peek(M + 24, Word), Some(32));
    assert_eq!(m.data_flash_activity().failures, 1);
}
#[test]
fn a_multi_sector_erase_honors_selection_and_suspends_without_shortening_the_operation() {
    let mut m = controlled(2, 8);
    assert!(m.initialize_data_flash(&[0; 65536]));
    erase(&mut m, 0xffff);
    assert_eq!(m.deadline(), 2 * ERASE);
    assert_eq!(m.peek(M + 16, Word), Some(15));
    assert_eq!(m.peek(M + 20, Word), Some(0));
    write(&mut m, M + 16, 0, 50);
    assert_eq!(m.peek(M + 16, Word), Some(15));
    write(&mut m, M, 7, 100);
    assert_eq!(m.deadline(), 2020);
    m.advance(2019);
    assert_eq!(m.data_flash_phase(), Phase::Suspending);
    assert_eq!(
        m.read(D + 16384, Word, 2019).unwrap_err().kind,
        FaultKind::WaitState
    );
    m.advance(2020);
    assert_eq!(m.data_flash_phase(), Phase::Suspended);
    assert_eq!(status(&m) & 0x407, 0x407);
    assert_eq!(m.read(D + 16384, Word, 2020), Ok(0));
    assert_eq!(m.read(D, Word, 2020), Ok(0));
    assert_eq!(m.data_flash_activity().indeterminate_reads, 1);
    assert_eq!(m.deadline(), u64::MAX);
    write(&mut m, M, 6, 2100);
    write(&mut m, M, 4, 2200);
    assert_eq!(m.data_flash_phase(), Phase::Suspended);
    write(&mut m, M, 7, 2300);
    write(&mut m, M, 5, 2400);
    let target = 2 * ERASE + 2300;
    assert_eq!(m.deadline(), target);
    m.advance(target - 1);
    assert_eq!(m.peek(D, Word), Some(0));
    m.advance(target);
    for (i, expected) in [255, 0, 255, 0].into_iter().enumerate() {
        let begin = i * 16384;
        assert!(
            m.data_flash()[begin..begin + 16384]
                .iter()
                .all(|&b| b == expected)
        );
    }
    let counts = m.data_flash_activity();
    assert_eq!(
        (counts.erased_sectors, counts.protected, counts.suspends),
        (2, 2, 1)
    );
}
#[test]
fn busy_reads_choose_wait_error_or_abort_from_the_flash_bridge() {
    let mut m = controlled(0, 0);
    program(&mut m, D, 0);
    let mut error = m.clone();
    let mut abort = m.clone();
    assert_eq!(
        m.read(D + 0x6000, Word, 4).unwrap_err().kind,
        FaultKind::WaitState
    );
    m.advance(PROG);
    assert_eq!(m.read(D, Word, PROG), Ok(0xaaaabbbb));
    assert_eq!(m.data_flash_activity().waits, 1);
    write(&mut error, PFCR1, 0, 4);
    assert_eq!(
        error.read(D, Byte, 4).unwrap_err().kind,
        FaultKind::TransferError
    );
    assert_eq!(error.data_flash_activity().blocked_reads, 1);
    assert_eq!(error.peek(M, Word).unwrap() & 0x4000, 0);
    error.advance(PROG);
    assert_eq!(error.read(D, Word, PROG), Ok(0xaaaabbbb));
    write(&mut abort, PFCR1, 0x10000, 4);
    assert_eq!(
        abort.read(D, Word, 4).unwrap_err().kind,
        FaultKind::WaitState
    );
    assert_eq!(abort.data_flash_phase(), Phase::Aborting);
    assert_eq!(abort.deadline(), 5);
    abort.advance(5);
    assert_eq!(status(&abort), 0x410);
    assert_eq!(abort.read(D, Word, 5), Ok(u32::MAX));
    assert_eq!(abort.data_flash_activity().interrupted, 1);
}
#[test]
fn interrupted_erases_cannot_commit_later() {
    let mut m = controlled(0, 0);
    assert!(m.initialize_data_flash(&[0; 65536]));
    erase(&mut m, 15);
    write(&mut m, M, 4, 900);
    assert_eq!(m.deadline(), 901);
    m.advance(901);
    assert_eq!(status(&m), 0x404);
    assert_eq!(m.data_flash_activity().last_change, None);
    m.advance(10 * ERASE);
    assert!(m.data_flash().iter().all(|&b| b == 0));
}

#[test]
fn the_same_dma_operand_resumes_after_busy_flash_instead_of_faulting_or_spinning() {
    use mpc5606s::Beat;
    let mut m = controlled(0, 0);
    program(&mut m, D, 0);
    let tcd = 0xfff45000;
    for (i, v) in [D, 1, 1, 0, 0x40000000, 0x10001, 0, 0x10001]
        .into_iter()
        .enumerate()
    {
        write(&mut m, tcd + 4 * i as u32, v, 0);
    }
    assert_eq!(m.deadline(), 8);
    m.advance(8);
    assert_eq!(m.poll_dma(8), None);
    m.advance(24);
    let beat = m.poll_dma(24).unwrap();
    assert_eq!(
        beat,
        Beat::Read {
            address: D,
            width: Byte
        }
    );
    let value = m.read(D, Byte, 24);
    assert_eq!(value.unwrap_err().kind, FaultKind::WaitState);
    m.complete_dma(value).unwrap();
    assert_eq!(m.poll_dma(24), None);
    assert_eq!(m.deadline(), PROG);
    m.advance(PROG);
    assert_eq!(m.poll_dma(PROG), Some(beat));
    let answer = m.read(D, Byte, PROG);
    m.complete_dma(answer).unwrap();
    assert_eq!(m.deadline(), PROG + 4);
    m.advance(PROG + 4);
    assert_eq!(
        m.poll_dma(PROG + 4),
        Some(Beat::Write {
            address: 0x40000000,
            value: 0xaa,
            width: Byte
        })
    );
}

#[test]
fn a_busy_read_notifies_ecsm_only_when_the_selected_policy_requests_it() {
    const MIR: u32 = 0xfff4001f;
    const INTC: u32 = 0xfff48000;
    for (mode, flag) in [(0x18080, 0), (0x18000, 0x10), (0x10080, 0), (0x10000, 0x20)] {
        let mut m = controlled(0, 0);
        write(&mut m, INTC, 1, 0);
        write(&mut m, INTC + 8, 0, 0);
        m.write(INTC + 64 + 9, Byte, 6, 0).unwrap();
        write(&mut m, PFCR1, mode, 0);
        program(&mut m, D, 0);
        assert_eq!(m.read(D, Word, 32).unwrap_err().kind, FaultKind::WaitState);
        assert_eq!(m.read(MIR, Byte, 32), Ok(flag));
        assert_eq!(m.interrupt(), if flag != 0 { Some(9) } else { None });
        m.advance(PROG);
        assert_eq!(m.read(MIR, Byte, PROG), Ok(flag));
        if flag != 0 {
            m.write(MIR, Byte, flag ^ 0x30, PROG).unwrap();
            write(&mut m, INTC + 24, 0, PROG);
            assert_eq!(m.interrupt(), Some(9));
            m.write(MIR, Byte, flag, PROG).unwrap();
            write(&mut m, INTC + 24, 0, PROG);
            assert_eq!(m.interrupt(), None);
            assert_eq!(m.peek(MIR, Byte), Some(0));
        }
    }
}
