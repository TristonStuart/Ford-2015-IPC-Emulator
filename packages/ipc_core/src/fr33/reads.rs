//! Compare host-side shortcuts against full device dispatch. The checks
//! include the last legal byte and transfers whose last lane is missing.
use super::*;
use Width::{Byte, Half, Three, Word};

fn patterned_board() -> Board {
    let mut images = ImageSet::default();
    let bytes: Vec<_> = (0..images::PROGRAM_SIZE)
        .map(|i| (i ^ (i >> 11)) as u8)
        .collect();
    let (pbl, exe) = bytes.split_at(images::PBL_SIZE);
    images.put(Slot::Pbl, pbl).unwrap();
    images.put(Slot::Application, exe).unwrap();
    Board::new(&images, Coverage::Strict, Default::default())
}

#[test]
fn idle_flash_matches_controller_reads_across_both_arrays() {
    let mut b = patterned_board();
    let before = b.next;
    for end in [4, 0x8000, 0x80000, images::PROGRAM_SIZE as u32] {
        for a in end - 4..=end + 1 {
            for w in [Byte, Half, Three, Word] {
                assert_eq!(b.read(a, w), b.read_device(a, w), "{a:#x} {w:?}");
            }
        }
    }
    assert_eq!(b.next, before);
    assert_eq!(b.data_flash_reads(), 0);
    assert_eq!(b.graphics_reads(), 0);
}

#[test]
fn ram_handles_all_widths_and_observes_live_writes_and_unmapped_lanes() {
    let mut b = patterned_board();
    for a in (0x4000_0000..0x4000_c000).step_by(4) {
        b.write(a, Word, a.rotate_left(13) ^ 0x1234_5678).unwrap();
    }
    for a in 0x3fff_ffff..=0x4000_c000 {
        for w in [Byte, Half, Three, Word] {
            assert_eq!(b.read(a, w), b.read_device(a, w), "{a:#x} {w:?}");
        }
    }
    b.write(0x4000_bffd, Three, 0x0055_aa01).unwrap();
    assert_eq!(b.read(0x4000_bffd, Three), Ok(0x55aa01));
    assert_eq!(
        b.read(0x4000_bffd, Word).unwrap_err().kind,
        FaultKind::Unmapped
    );
    assert_eq!(b.read(0x4000_bfff, Byte), Ok(1));
    assert_eq!(
        b.read(0x4000_c000, Byte).unwrap_err().kind,
        FaultKind::Unmapped
    );
}
