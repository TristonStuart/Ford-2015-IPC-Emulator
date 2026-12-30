//! The simulated serial device is an ascending sequence, independent
//! of all real firmware inputs. At reset one SCLK spans four reference ticks.
use e200::{FaultKind, Width::*};
use mpc5606s::{Beat, Coverage, Peripherals, ResetCause};
const Q: u32 = 0xfffa8000;
const IC: u32 = Q + 0x104;
const RX: u32 = Q + 0x10c;
const RBDR: u32 = Q + 0x110;
const STATUS: u32 = Q + 0x15c;
const FLAGS: u32 = Q + 0x160;
const ENABLE: u32 = Q + 0x164;
const WINDOW: u32 = 0x87ff_fffc;
const READY: u32 = 1 << 16;
const OVER: u32 = 1 << 17;
const DMA: u32 = 0xfff44000;
const MUX: u32 = 0xfffdc000;
const DRAIN: u32 = 1 << 21;
fn controller() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.attach_graphics((0..512).map(|n| n as u8).collect::<Vec<_>>().into());
    m.write(Q, Word, 0x88, 0).unwrap();
    m
}
fn word(m: &Peripherals, a: u32) -> u32 {
    m.peek(a, Word).unwrap()
}
fn head(m: &Peripherals) -> u32 {
    m.serial_window(WINDOW, Word).unwrap()
}
#[test]
fn bytes_arrive_on_word_edges_and_emptying_a_partial_tail_advances_rdctr_by_four() {
    let mut m = controller();
    m.write(IC, Word, 7 << 16 | 3, 0).unwrap();
    assert_eq!(m.deadline(), 256);
    m.advance(255);
    assert_eq!((word(&m, RX), word(&m, STATUS), head(&m)), (0, 3, 0));
    m.advance(256);
    assert_eq!(word(&m, STATUS), 3 | READY);
    assert_eq!(word(&m, RX), 4 << 8);
    assert_eq!(word(&m, FLAGS) & 1, 0);
    assert_eq!((head(&m), head(&m)), (0x00010203, 0x00010203));
    assert_eq!(word(&m, RBDR), 0x00010203);
    m.write(FLAGS, Word, READY, 300).unwrap();
    assert_eq!(word(&m, STATUS), 3);
    assert_eq!(word(&m, RX), 4 << 16);
    m.advance(351);
    assert_eq!(head(&m), 0);
    m.advance(352);
    assert_eq!(word(&m, STATUS), READY);
    assert_eq!(word(&m, RX), (4 << 16) | (3 << 8));
    assert_eq!(word(&m, FLAGS) & (READY | 1), READY | 1);
    assert_eq!(head(&m), 0x04050600);
    m.write(FLAGS, Word, READY, 360).unwrap();
    assert_eq!(word(&m, RX), 8 << 16);
    assert_eq!(word(&m, FLAGS) & (READY | 1), 1);
    m.write(FLAGS, Word, READY, 361).unwrap();
    assert_eq!(word(&m, RX), 8 << 16);
    m.write(Q, Word, 0x488, 362).unwrap();
    assert_eq!(word(&m, RX), 0);
}

#[test]
fn unread_words_do_not_get_overwritten_and_overflow_interrupt_precedes_a_new_command() {
    let mut m = controller();
    let intc = 0xfff48000;
    m.write(intc, Word, 1, 0).unwrap();
    m.write(intc + 8, Word, 0, 0).unwrap();
    m.write(intc + 64 + 201, Byte, 5, 0).unwrap();
    m.write(ENABLE, Word, OVER, 0).unwrap();
    m.write(IC, Word, 128 << 16 | 3, 0).unwrap();
    let full = 4 * (32 + 60 * 8);
    m.advance(full);
    assert_eq!(word(&m, STATUS), 3 | READY | (1 << 19));
    assert_eq!(word(&m, RX), 60 << 8);
    assert_eq!(m.interrupt(), None);
    let mut saved = m.clone();
    let at = full + 4 * 32;
    m.advance(at);
    assert_eq!(word(&m, FLAGS) & (OVER | 1), OVER | 1);
    assert_eq!(word(&m, STATUS) & 3, 0);
    assert_eq!(m.interrupt(), Some(201));
    assert_eq!(head(&m), 0x00010203);
    assert_eq!(word(&m, RBDR + 56), 0x38393a3b);
    assert_eq!(m.quadspi_activity().overflows, 1);
    assert_eq!(m.quadspi_activity().completed, 0);
    assert_eq!(m.quadspi_activity().received, 60);
    m.write(FLAGS, Word, OVER | 1 | READY, at).unwrap();
    assert_eq!(head(&m), 0x04050607);
    assert_eq!(m.interrupt(), None);
    m.write(IC, Word, 1 << 16 | 0x35, at).unwrap();
    m.advance(at + 64);
    assert_eq!(head(&m), 0x04050607);
    assert_eq!(word(&m, RBDR), 0x02000000);
    assert_eq!(word(&m, RX), 4 << 16 | 57 << 8);
    // The other branch drains a word just in time. Position zero
    // now holds bytes 60..63, while position one is still the head.
    saved.write(FLAGS, Word, READY, at - 1).unwrap();
    saved.advance(at);
    assert_eq!(saved.quadspi_activity().pending, 64);
    assert_eq!(saved.quadspi_activity().overflows, 0);
    assert_eq!(word(&saved, RBDR), 0x3c3d3e3f);
    saved.reset_at(ResetCause::Host, at + 1);
    saved.advance(at + 5000);
    assert_eq!(saved.quadspi_activity().interrupted, 1);
    assert_eq!(head(&saved), 0);
}

fn stream(m: &mut Peripherals, number: u32) {
    let iterations = number.div_ceil(4);
    for (i, value) in [
        WINDOW,
        0x02020000,
        4,
        0,
        0x40000000,
        (iterations << 16) | 4,
        0,
        (iterations << 16) | 8,
    ]
    .into_iter()
    .enumerate()
    {
        m.write(DMA + 0x1000 + 4 * i as u32, Word, value, 0)
            .unwrap()
    }
    m.write(MUX, Byte, 0x86, 0).unwrap();
    m.write(DMA + 12, Word, 1, 0).unwrap();
    m.write(ENABLE, Word, DRAIN, 0).unwrap();
    m.write(IC, Word, (number << 16) | 3, 0).unwrap();
}
fn service(m: &mut Peripherals, now: u64, bytes: &mut Vec<u8>) {
    m.advance(now);
    while let Some(beat) = m.poll_dma(now) {
        let data = match beat {
            Beat::Read { address, width } => {
                assert_eq!((address, width), (WINDOW, Word));
                let expected = head(m);
                let value = m
                    .serial_dma_window(address, width, now)
                    .expect("DMA uses the drain window");
                assert_eq!(value, expected);
                value
            }
            Beat::Write {
                address,
                width,
                value,
            } => {
                assert_eq!(address, 0x40000000 + bytes.len() as u32);
                assert_eq!(width, Word);
                bytes.extend(value.to_be_bytes());
                0
            }
        };
        m.complete_dma(Ok(data)).unwrap();
    }
}

#[test]
fn dma_receives_more_than_four_complete_rotations_with_a_short_last_word() {
    let mut m = controller();
    stream(&mut m, 275);
    let mut bytes = Vec::new();
    service(&mut m, 256, &mut bytes);
    assert_eq!(word(&m, DMA + 52) & 1, 1);
    assert_eq!(word(&m, RX), 4 << 8);
    assert_eq!(m.quadspi_activity().dma_drained, 0);
    // A subword probe and CPU peek must never consume the entry.
    assert_eq!(m.serial_dma_window(WINDOW, Byte, 256), None);
    assert_eq!(head(&m), 0x00010203);
    let mut copy = None;
    for _ in 0..1000 {
        let due = m.deadline();
        if due == u64::MAX || due > 20_000 {
            break;
        }
        service(&mut m, due, &mut bytes);
        if copy.is_none() && bytes.len() >= 120 {
            copy = Some(m.clone())
        }
    }
    let mut expected = (0..275).map(|v| v as u8).collect::<Vec<_>>();
    expected.push(0);
    assert_eq!(bytes, expected);
    let stats = m.quadspi_activity();
    assert_eq!(
        (stats.commands, stats.completed, stats.overflows),
        (1, 1, 0)
    );
    assert_eq!(
        (stats.received, stats.dma_drained, stats.drained),
        (275, 69, 0)
    );
    assert_eq!(word(&m, RX), 276 << 16);
    assert_eq!(word(&m, DMA + 52) & 1, 0);
    assert_eq!(word(&m, DMA + 12) & 1, 0);
    let mut restored = copy.unwrap();
    let mut replay = bytes[..120].to_vec();
    for _ in 0..900 {
        let due = restored.deadline();
        if due == u64::MAX || due > 20_000 {
            break;
        }
        service(&mut restored, due, &mut replay);
    }
    assert_eq!(replay, bytes);
    assert_eq!(restored.quadspi_activity(), stats);
}

#[test]
fn quad_dual_and_single_reads_use_command_specific_clocks_and_identical_byte_order() {
    for (opcode, periods) in [
        (3, 64),
        (0x0b, 72),
        (0x3b, 56),
        (0xbb, 40),
        (0x6b, 48),
        (0xeb, 28),
    ] {
        let mut m = controller();
        m.write(Q + 0x100, Word, 3, 0).unwrap();
        m.write(IC, Word, (4 << 16) | opcode, 0).unwrap();
        assert_eq!(m.deadline(), periods * 4);
        m.advance(periods * 4 - 1);
        assert_eq!(head(&m), 0);
        m.advance(periods * 4);
        assert_eq!(head(&m), 0x03040506);
    }
    let mut m = controller();
    assert_eq!(
        m.write(IC, Word, 4 << 16 | 0x35, 0).unwrap_err().kind,
        FaultKind::UnsupportedRegister
    );
    m.write(Q, Word, 0x4088, 0).unwrap();
    m.write(Q + 0x108, Word, 1, 0).unwrap();
    m.write(Q, Word, 0x88, 0).unwrap();
    m.write(IC, Word, 4 << 16 | 3, 0).unwrap();
    assert_eq!(m.deadline(), 512);
}

#[test]
fn enabling_dma_on_a_full_buffer_or_switching_modes_recomputes_the_shared_request() {
    let mut m = controller();
    m.write(MUX, Byte, 0x86, 0).unwrap();
    m.write(IC, Word, 60 << 16 | 3, 0).unwrap();
    m.advance(2048);
    assert_eq!(m.quadspi_activity().buffered, 60);
    assert_eq!(word(&m, DMA + 52) & 1, 0);
    m.write(ENABLE, Word, DRAIN, 2048).unwrap();
    assert_eq!(word(&m, DMA + 52) & 1, 1);
    m.write(Q, Word, 0x4001, 2050).unwrap();
    assert_eq!(word(&m, DMA + 52) & 1, 0);
    assert_eq!(m.quadspi_activity().buffered, 0);
}
