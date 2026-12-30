//! Synthetic descriptors and buses. All deadlines are in reference ticks.
use e200::{Access, BusFault, FaultKind, Width::*};
use mpc5606s::{Beat, Coverage, Peripherals, ResetCause};
const DMA: u32 = 0xfff44000;
const MUX: u32 = 0xfffdc000;
const TCD: u32 = DMA + 0x1000;
const INTC: u32 = 0xfff48000;
const I2C: u32 = 0xffe34000;
fn write(m: &mut Peripherals, a: u32, v: u32) {
    m.write(a, Word, v, 0).unwrap();
}
fn descriptor(m: &mut Peripherals, n: u32, src: u32, dst: u32, size: u32, citer: u32, csr: u32) {
    let p = TCD + 32 * n;
    write(m, p, src);
    write(m, p + 4, 1);
    write(m, p + 8, size);
    write(m, p + 12, 0);
    write(m, p + 16, dst);
    write(m, p + 20, citer << 16 | 1);
    write(m, p + 24, 0);
    write(m, p + 28, citer << 16 | csr);
}
fn until(m: &mut Peripherals, now: u64) -> Vec<Beat> {
    m.advance(now);
    let mut beats = vec![];
    while let Some(op) = m.poll_dma(now) {
        beats.push(op);
        let data = match op {
            Beat::Read { address, .. } => address & 255,
            Beat::Write {
                address,
                width,
                value,
            } => {
                if Peripherals::mapped(address) {
                    m.write(address, width, value, now).unwrap();
                }
                0
            }
        };
        m.complete_dma(Ok(data)).unwrap();
    }
    beats
}
fn controller() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    write(&mut m, INTC, 1);
    write(&mut m, INTC + 8, 0);
    for n in [10, 11, 12, 13, 126] {
        m.write(INTC + 64 + n, Byte, 5, 0).unwrap();
    }
    m
}
#[test]
fn active_done_and_interrupt_follow_the_final_beat() {
    let mut m = controller();
    descriptor(&mut m, 0, 0x10, 0x100, 2, 1, 3);
    assert_eq!(m.deadline(), 8);
    assert_eq!(m.peek(TCD + 30, Half), Some(3));
    assert!(until(&mut m, 8).is_empty());
    assert_eq!(m.peek(TCD + 30, Half), Some(0x42));
    assert_eq!(
        until(&mut m, 24),
        [Beat::Read {
            address: 16,
            width: Byte
        }]
    );
    let mut copy = m.clone();
    assert_eq!(
        until(&mut m, 28),
        [Beat::Write {
            address: 0x100,
            value: 16,
            width: Byte
        }]
    );
    assert_eq!(
        until(&mut m, 36),
        [
            Beat::Read {
                address: 17,
                width: Byte
            },
            Beat::Write {
                address: 0x101,
                width: Byte,
                value: 17
            }
        ]
    );
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.dma_count, 0);
    let due = m.deadline();
    until(&mut m, due);
    assert_eq!(m.interrupt(), Some(11));
    assert_eq!(m.peek(TCD + 30, Half), Some(0x82));
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.peek(TCD, Word), Some(18));
    assert_eq!(m.peek(TCD + 16, Word), Some(0x102));
    assert_eq!(until(&mut copy, due).len(), 3);
    assert_eq!(copy.peek(TCD, Word), m.peek(TCD, Word));
    assert_eq!(copy.interrupt(), Some(11));
    m.write(DMA + 28, Byte, 0, due).unwrap();
    m.write(INTC + 24, Word, 0, due).unwrap();
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.peek(DMA + 36, Word), Some(0));
    m.write(DMA + 31, Byte, 0, due).unwrap();
    assert_eq!(m.peek(TCD + 30, Half), Some(2));
}
#[test]
fn single_start_executes_one_minor_loop_self_link_chains_the_rest() {
    let mut m = controller();
    descriptor(&mut m, 0, 0, 0x80, 1, 3, 1);
    assert_eq!(until(&mut m, 200).len(), 2);
    assert_eq!(m.peek(TCD + 20, Half), Some(2));
    assert_eq!(m.dma_count, 0);
    assert_eq!(m.deadline(), u64::MAX);
    let mut other = controller();
    descriptor(&mut other, 1, 0, 0x80, 1, 0x8203, 3);
    assert_eq!(until(&mut other, 400).len(), 6);
    assert_eq!(other.dma_count, 1);
    assert_eq!(other.interrupt(), Some(12));
    assert_eq!(other.peek(TCD + 32 + 20, Half), Some(0x8203));
}
#[test]
fn destination_minor_offset_and_last_adjustment_are_distinct() {
    let mut m = controller();
    write(&mut m, DMA, 128);
    descriptor(&mut m, 0, 0, 0x20, 0x40000000 | (6 << 10) | 2, 0x8002, 0);
    write(&mut m, TCD + 24, 0u32.wrapping_sub(10));
    m.write(DMA + 30, Byte, 0, 0).unwrap();
    let destinations: Vec<_> = until(&mut m, 400)
        .into_iter()
        .filter_map(|b| match b {
            Beat::Write { address, .. } => Some(address),
            _ => None,
        })
        .collect();
    assert_eq!(destinations, [32, 33, 40, 41]);
    assert_eq!(m.peek(TCD + 16, Word), Some(32));
}
#[test]
fn mixed_widths_stage_bytes_before_writing_big_endian_word() {
    let mut m = controller();
    descriptor(&mut m, 0, 0x10, 0x200, 4, 1, 0);
    m.write(TCD + 4, Half, 2, 0).unwrap();
    m.write(TCD + 22, Half, 4, 0).unwrap();
    m.write(DMA + 30, Byte, 0, 0).unwrap();
    let beats = until(&mut m, 256);
    assert_eq!(beats.len(), 5);
    assert_eq!(
        beats[4],
        Beat::Write {
            address: 0x200,
            width: Word,
            value: 0x10111213
        }
    );
}
#[test]
fn hardware_requests_obey_both_erq_and_mux_and_stop_on_dreq() {
    let mut m = controller();
    descriptor(&mut m, 2, 0x15, 0x200, 1, 2, 10);
    m.write(MUX + 2, Byte, 0x89, 0).unwrap();
    assert!(m.dma_request(9, true, 0));
    assert_eq!(m.peek(DMA + 52, Word), Some(4));
    assert_eq!(m.deadline(), u64::MAX);
    m.write(DMA + 24, Byte, 2, 100).unwrap();
    assert_eq!(until(&mut m, 300).len(), 4);
    assert_eq!(m.peek(DMA + 12, Word), Some(0));
    assert_eq!(m.interrupt(), Some(13));
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn configuration_and_bus_errors_are_not_cpu_exceptions() {
    let mut m = controller();
    m.write(DMA + 26, Byte, 0x40, 0).unwrap();
    descriptor(&mut m, 0, 0, 0x200, 0, 1, 3);
    until(&mut m, 24);
    assert_eq!(m.peek(DMA + 4, Word), Some(0x80000008));
    assert_eq!(m.peek(DMA + 44, Word), Some(1));
    assert_eq!(m.interrupt(), Some(10));
    assert_eq!(m.dma_count, 0);
    m.write(DMA + 29, Byte, 0, 24).unwrap();
    assert_eq!(m.peek(DMA + 4, Word).unwrap() >> 31, 0);
    let mut n = controller();
    descriptor(&mut n, 1, 0x70, 0x80, 1, 1, 1);
    let fault = BusFault {
        address: 0x70,
        width: Byte,
        access: Access::Read,
        kind: FaultKind::TransferError,
    };
    assert!(n.poll_dma(24).is_some());
    n.complete_dma(Err(fault)).unwrap();
    assert_eq!(n.peek(DMA + 4, Word), Some(0x80000102));
    assert_eq!(n.peek(DMA + 44, Word), Some(2));
    assert_eq!(n.dma_count, 0);
}
#[test]
fn reset_cancels_an_inflight_transfer_and_a_large_count_is_not_an_instant_host_copy() {
    let mut m = controller();
    descriptor(&mut m, 0, 0, 0x80, 0x2000000, 1, 1);
    assert_eq!(until(&mut m, 28).len(), 2);
    assert_eq!(m.dma_count, 0);
    m.reset_at(ResetCause::Host, 32);
    assert!(until(&mut m, 2000).is_empty());
    assert_eq!(m.dma_count, 0);
}
#[test]
fn i2c_without_peer_nacks_on_ninth_clock_and_does_not_trigger_dma() {
    let mut m = controller();
    m.write(MUX + 2, Byte, 0x89, 0).unwrap();
    m.write(I2C + 2, Byte, 0, 0).unwrap();
    m.write(I2C + 2, Byte, 0x72, 0).unwrap();
    m.write(I2C + 4, Byte, 0xc0, 0).unwrap();
    assert_eq!(m.deadline(), 720);
    until(&mut m, 719);
    assert_eq!(m.interrupt(), None);
    assert_eq!(m.peek(I2C + 3, Byte), Some(32));
    until(&mut m, 720);
    assert_eq!(m.interrupt(), Some(126));
    assert_eq!(m.peek(I2C + 3, Byte), Some(0xa3));
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    m.write(I2C + 3, Byte, 2, 720).unwrap();
    assert_eq!(m.peek(I2C + 3, Byte), Some(0xa1));
}
#[test]
fn peer_ack_moves_one_byte_per_request_through_real_i2c_data_register() {
    let mut m = controller();
    descriptor(&mut m, 2, 0x24, I2C + 4, 1, 2, 10);
    m.write(TCD + 64 + 22, Half, 0, 0).unwrap();
    m.write(MUX + 2, Byte, 0x89, 0).unwrap();
    m.write(DMA + 24, Byte, 2, 0).unwrap();
    assert!(m.attach_i2c(1, 0x60, [0; 256]));
    m.write(I2C + 2, Byte, 0, 0).unwrap();
    m.write(I2C + 2, Byte, 0x72, 0).unwrap();
    m.write(I2C + 4, Byte, 0xc0, 0).unwrap();
    let mut ops = Vec::new();
    for _ in 0..20 {
        let now = m.deadline();
        if now == u64::MAX {
            break;
        }
        ops.extend(until(&mut m, now));
    }
    assert_eq!(ops.len(), 4);
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.i2c_activity(1).unwrap().bytes, 3);
    assert_eq!(m.i2c_memory(1, 0x60).unwrap()[0x24], 0x25);
    assert_eq!(m.interrupt(), Some(13));
    m.reset_at(ResetCause::Host, 3000);
    assert_eq!(m.i2c_memory(1, 0x60).unwrap()[0x24], 0x25);
}

#[test]
fn idle_control_cancel_is_a_self_clearing_request() {
    let mut m = controller();
    write(&mut m, DMA, 0x1e400);
    assert_eq!(m.peek(DMA, Word), Some(0xe400));
    assert_eq!(m.peek(DMA + 4, Word), Some(0));
    assert_eq!(m.peek(DMA + 44, Word), Some(0));
    assert_eq!(m.interrupt(), None);
}
#[test]
fn cancellation_finishes_only_the_current_read_write_group() {
    let mut m = controller();
    descriptor(&mut m, 0, 0x10, 0x100, 10, 1, 3);
    assert_eq!(until(&mut m, 24).len(), 1);
    let mut faulted = m.clone();
    m.write(DMA, Word, 1 << 17, 24).unwrap();
    faulted.write(DMA + 20, Word, 1, 24).unwrap();
    faulted.write(DMA, Word, 1 << 16, 24).unwrap();
    for c in [&mut m, &mut faulted] {
        assert_eq!(
            until(c, 200),
            [Beat::Write {
                address: 0x100,
                width: Byte,
                value: 0x10
            }]
        );
        assert_eq!(c.peek(DMA, Word).unwrap() & 0x30000, 0);
        assert_eq!(c.peek(TCD + 30, Half).unwrap() & 64, 0)
    }
    assert_eq!(m.interrupt(), Some(11));
    assert_eq!(m.peek(DMA + 4, Word), Some(0));
    assert_eq!(m.peek(TCD + 16, Word), Some(0x101));
    assert_eq!(faulted.interrupt(), Some(10));
    assert_eq!(faulted.peek(DMA + 4, Word), Some(0x80010000));
    assert_eq!(faulted.peek(DMA + 44, Word), Some(1))
}
#[test]
fn mixed_width_cancel_never_leaves_a_partial_destination_group() {
    let mut m = controller();
    descriptor(&mut m, 0, 0x10, 0x200, 8, 1, 0);
    m.write(TCD + 4, Half, 2, 0).unwrap();
    m.write(TCD + 22, Half, 4, 0).unwrap();
    m.write(DMA + 30, Byte, 0, 0).unwrap();
    assert_eq!(until(&mut m, 24).len(), 1);
    m.write(DMA, Word, 1 << 17, 24).unwrap();
    let beats = until(&mut m, 150);
    assert_eq!(beats.len(), 4);
    assert_eq!(
        beats.last(),
        Some(&Beat::Write {
            address: 0x200,
            width: Word,
            value: 0x10111213
        })
    )
}

const RELOAD: u32 = 0x40000100;
fn link_first(m: &mut Peripherals, ptr: u32, csr: u32) {
    descriptor(m, 0, 0x13, 0x200, 1, 1, csr);
    write(m, TCD + 24, ptr);
}
fn next_descriptor(csr: u32) -> [u32; 8] {
    [0x26, 1, 1, 0, 0x180, 0x10001, 0, 0x10000 | csr]
}
fn reload_word(m: &mut Peripherals, i: u32, value: u32) {
    let at = 44 + 4 * u64::from(i);
    assert_eq!(m.deadline(), at);
    m.advance(at);
    assert_eq!(
        m.poll_dma(at),
        Some(Beat::Read {
            address: RELOAD + 4 * i,
            width: Word
        })
    );
    m.complete_dma(Ok(value)).unwrap();
}
#[test]
fn scatter_reads_eight_words_before_installing_and_arbitrating_a_new_descriptor() {
    let mut m = controller();
    write(&mut m, DMA + 12, 1);
    link_first(&mut m, RELOAD, 0x1b);
    assert_eq!(
        until(&mut m, 43),
        [
            Beat::Read {
                address: 0x13,
                width: Byte
            },
            Beat::Write {
                address: 0x200,
                width: Byte,
                value: 0x13
            },
        ]
    );
    assert_eq!(m.peek(DMA + 36, Word), Some(0));
    let words = next_descriptor(3);
    for (i, value) in words.into_iter().enumerate() {
        reload_word(&mut m, i as u32, value);
        assert_eq!(m.peek(DMA + 36, Word), Some(1));
        assert_eq!(m.peek(DMA + 12, Word), Some(0));
        assert_eq!(m.peek(TCD, Word), Some(0x14));
        assert_eq!(m.peek(TCD + 16, Word), Some(0x201));
        assert_eq!(m.peek(TCD + 30, Half).unwrap() & 0xc0, 64);
    }
    assert_eq!(m.deadline(), 76);
    assert!(until(&mut m, 76).is_empty());
    assert_eq!(m.peek(TCD, Word), Some(0x26));
    assert_eq!(m.peek(TCD + 30, Half), Some(0x83));
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.deadline(), 84);
    assert_eq!(
        until(&mut m, 200),
        [
            Beat::Read {
                address: 0x26,
                width: Byte
            },
            Beat::Write {
                address: 0x180,
                width: Byte,
                value: 0x26
            },
        ]
    );
    assert_eq!(m.dma_count, 2);
    assert_eq!(m.peek(TCD + 30, Half), Some(0x82));
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn the_scatter_alignment_fault_happens_after_the_old_payload_not_on_channel_start() {
    let mut m = controller();
    m.write(DMA + 26, Byte, 0, 0).unwrap();
    link_first(&mut m, RELOAD + 4, 0x11);
    assert_eq!(until(&mut m, 43).len(), 2);
    assert_eq!(m.peek(DMA + 4, Word), Some(0));
    assert!(until(&mut m, 44).is_empty());
    assert_eq!(m.interrupt(), Some(10));
    assert_eq!(m.peek(DMA + 4, Word), Some(0x80000004));
    assert_eq!(m.peek(TCD + 16, Word), Some(0x201));
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.deadline(), u64::MAX);
}
#[test]
fn dynamic_scatter_is_sampled_at_retirement_and_writes_after_done_cannot_relink() {
    let mut m = controller();
    link_first(&mut m, RELOAD, 1);
    assert_eq!(until(&mut m, 28).len(), 2);
    m.write(TCD + 30, Half, 0x10, 30).unwrap();
    for (i, word) in next_descriptor(0).into_iter().enumerate() {
        reload_word(&mut m, i as u32, word);
    }
    assert!(until(&mut m, 200).is_empty());
    assert_eq!(m.peek(TCD, Word), Some(0x26));
    assert_eq!(m.peek(TCD + 30, Half), Some(128));
    m.write(TCD + 30, Half, 0x30, 201).unwrap();
    assert_eq!(m.peek(TCD + 30, Half), Some(128));
    m.write(DMA + 31, Byte, 0, 202).unwrap();
    m.write(TCD + 30, Half, 0x30, 203).unwrap();
    assert_eq!(m.peek(TCD + 30, Half), Some(0x30));
}
#[test]
fn a_partial_descriptor_is_in_a_checkpoint_but_never_installed_after_a_bus_error() {
    let mut m = controller();
    link_first(&mut m, RELOAD, 0x11);
    until(&mut m, 43);
    let words = next_descriptor(0);
    for (i, v) in words[..4].iter().enumerate() {
        reload_word(&mut m, i as u32, *v)
    }
    let mut healthy = m.clone();
    assert!(m.poll_dma(60).is_some());
    m.complete_dma(Err(BusFault {
        address: RELOAD + 16,
        access: Access::Read,
        width: Word,
        kind: FaultKind::Unmapped,
    }))
    .unwrap();
    assert_eq!(m.peek(DMA + 4, Word), Some(0x80000002));
    assert_eq!(m.peek(TCD, Word), Some(0x14));
    assert_eq!(m.deadline(), u64::MAX);
    for (i, v) in words[4..].iter().enumerate() {
        reload_word(&mut healthy, 4 + i as u32, *v)
    }
    assert!(until(&mut healthy, 76).is_empty());
    assert_eq!(healthy.peek(TCD, Word), Some(0x26));
    assert_eq!(healthy.peek(DMA + 4, Word), Some(0));
}

#[test]
fn a_minor_link_mismatch_is_reported_only_after_the_first_minor_transfer() {
    let mut m = controller();
    descriptor(&mut m, 0, 0x11, 0x20, 1, 0x8202, 1);
    m.write(TCD + 28, Half, 2, 0).unwrap();
    assert_eq!(until(&mut m, 43).len(), 2);
    assert_eq!(m.peek(DMA + 4, Word), Some(0));
    assert!(until(&mut m, 44).is_empty());
    assert_eq!(m.peek(DMA + 4, Word), Some(0x80000008));
    assert_eq!(m.peek(TCD + 16, Word), Some(0x21));
    assert_eq!(m.peek(TCD + 20, Half), Some(0x8201));
}

#[test]
fn a_major_link_waits_until_the_reload_finishes_and_uses_the_original_target() {
    let mut m = controller();
    descriptor(&mut m, 1, 0x32, 0x43, 1, 1, 0);
    link_first(&mut m, RELOAD, 0x131);
    until(&mut m, 43);
    for (i, word) in next_descriptor(0).into_iter().enumerate() {
        reload_word(&mut m, i as u32, word);
        assert_eq!(m.peek(TCD + 62, Half), Some(0));
    }
    assert!(until(&mut m, 76).is_empty());
    assert_eq!(m.peek(TCD + 62, Half), Some(1));
    assert_eq!(
        until(&mut m, 200),
        [
            Beat::Read {
                address: 0x32,
                width: Byte
            },
            Beat::Write {
                address: 0x43,
                width: Byte,
                value: 0x32
            },
        ]
    );
}

#[test]
fn descriptor_cancellation_finishes_a_group_or_reports_ecx() {
    for (cmd, accepted) in [(1 << 17, true), (1 << 16, false)] {
        let mut m = controller();
        link_first(&mut m, RELOAD, 0x11);
        until(&mut m, 43);
        for (i, v) in next_descriptor(0).into_iter().enumerate() {
            reload_word(&mut m, i as u32, v);
            if i == 1 {
                m.write(DMA, Word, cmd, 48).unwrap()
            }
        }
        assert!(until(&mut m, 76).is_empty());
        assert_eq!(m.peek(TCD, Word), Some(if accepted { 0x26 } else { 0x14 }));
        assert_eq!(
            m.peek(DMA + 4, Word),
            Some(if accepted { 0 } else { 0x80010000 })
        );
    }
}

const PIT: u32 = 0xc3ff0100;
const PRIORITY: u32 = DMA + 0x100;
fn periodic(m: &mut Peripherals, ch: u32, source: u32) {
    descriptor(m, ch, 0x70, 0x200, 1, 2, 8);
    m.write(MUX + ch, Byte, 0xc0 | source, 0).unwrap();
    m.write(DMA + 24, Byte, ch, 0).unwrap();
    write(m, PIT - 256, 0);
    write(m, PIT + 16 * ch, 31);
    write(m, PIT + 16 * ch + 8, 1);
}
#[test]
fn a_periodic_grant_needs_an_asserted_source_and_survives_without_a_pit_interrupt() {
    let mut m = controller();
    periodic(&mut m, 2, 9);
    assert_eq!(m.deadline(), 128);
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    assert!(until(&mut m, 128).is_empty());
    assert_eq!(m.peek(PIT + 16 * 2 + 12, Word), Some(1));
    assert_eq!(m.interrupt(), None);
    m.dma_request(9, true, 129);
    assert!(until(&mut m, 255).is_empty());
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    assert!(until(&mut m, 256).is_empty());
    assert_eq!(m.peek(DMA + 52, Word), Some(4));
    assert_eq!(m.deadline(), 264);
    m.dma_request(9, false, 257);
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    m.dma_request(9, true, 258);
    assert_eq!(m.deadline(), 384);
    assert!(until(&mut m, 384).is_empty());
    assert!(until(&mut m, 392).is_empty());
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
    assert_eq!(until(&mut m, 450).len(), 2);
    assert_eq!(m.peek(TCD + 64 + 20, Half), Some(1));
    assert_eq!(m.dma_count, 0);
    assert!(until(&mut m, 511).is_empty());
    assert_eq!(until(&mut m, 570).len(), 2);
    assert_eq!(m.dma_count, 1);
    assert_eq!(m.peek(DMA + 12, Word), Some(0));
}

#[test]
fn all_four_pit_lanes_gate_always_on_sources_and_other_lanes_ignore_trigger() {
    for lane in 0..4 {
        let mut m = controller();
        periodic(&mut m, lane, 56 + lane);
        assert!(until(&mut m, 127).is_empty());
        assert_eq!(until(&mut m, 200).len(), 2);
        assert_eq!(m.deadline(), 256);
        assert_eq!(until(&mut m, 355).len(), 2);
        assert_eq!(m.dma_count, 1);
    }
    let mut m = controller();
    m.write(MUX + 4, Byte, 0xf8, 0).unwrap();
    assert_eq!(m.peek(MUX + 4, Byte), Some(0xb8));
    assert_eq!(m.peek(DMA + 52, Word), Some(16));
    m.write(MUX + 4, Byte, 0, 0).unwrap();
    m.write(MUX + 4, Byte, 0x80 | 41, 0).unwrap();
    assert_eq!(m.peek(DMA + 52, Word), Some(0));
}

fn high_request() -> Peripherals {
    let mut m = controller();
    m.write(PRIORITY, Byte, 0x80, 0).unwrap();
    descriptor(&mut m, 1, 0x20, 0x200, 2, 1, 0);
    descriptor(&mut m, 2, 0x30, 0x300, 1, 1, 0);
    descriptor(&mut m, 0, 0x10, 0x100, 3, 1, 1);
    assert_eq!(
        until(&mut m, 24),
        [Beat::Read {
            address: 0x10,
            width: Byte
        }]
    );
    m.write(DMA + 30, Byte, 1, 25).unwrap();
    m
}
fn reads(m: &mut Peripherals, now: u64) -> Vec<u32> {
    until(m, now)
        .into_iter()
        .filter_map(|b| match b {
            Beat::Read { address, .. } => Some(address),
            _ => None,
        })
        .collect()
}
#[test]
fn one_level_of_preemption_keeps_the_staged_write_and_resumes_before_yielding_again() {
    let mut m = high_request();
    assert_eq!(
        until(&mut m, 28),
        [Beat::Write {
            address: 0x100,
            width: Byte,
            value: 0x10
        }]
    );
    assert!(until(&mut m, 32).is_empty());
    for ch in [0, 1] {
        assert_eq!(m.peek(TCD + ch * 32 + 30, Half).unwrap() & 64, 64);
    }
    m.write(PRIORITY + 1, Byte, 0x81, 33).unwrap();
    m.write(DMA + 30, Byte, 2, 34).unwrap();
    let mut checkpoint = m.clone();
    for c in [&mut m, &mut checkpoint] {
        // Channel 2 cannot preempt the preemptor. Channel 0 must
        // complete one more group before it can yield to 2.
        assert_eq!(reads(c, 500), [0x20, 0x21, 0x11, 0x30, 0x12]);
        assert_eq!(c.dma_count, 3);
        assert_eq!(c.peek(TCD + 16, Word), Some(0x103));
        assert_eq!(c.peek(TCD + 32 + 16, Word), Some(0x202));
    }
}
#[test]
fn disable_preempt_ability_and_round_robin_each_prevent_a_mid_loop_switch() {
    for (a, w, value) in [
        (PRIORITY, Byte, 0),
        (PRIORITY + 1, Byte, 0x41),
        (DMA, Word, 4),
        (DMA, Word, 8),
    ] {
        let mut m = high_request();
        m.write(a, w, value, 26).unwrap();
        assert_eq!(reads(&mut m, 300), [0x11, 0x12, 0x20, 0x21]);
    }
}
#[test]
fn fixed_arbitration_detects_duplicate_priorities_at_activation() {
    let mut m = controller();
    m.write(PRIORITY + 1, Byte, 0, 0).unwrap();
    m.write(DMA + 26, Byte, 0, 0).unwrap();
    descriptor(&mut m, 0, 0, 32, 1, 1, 1);
    let mut round = m.clone();
    round.write(DMA, Word, 4, 0).unwrap();
    assert_eq!(reads(&mut round, 60), [0]);
    assert!(until(&mut m, 7).is_empty());
    assert_eq!(m.peek(DMA + 4, Word), Some(0));
    assert!(until(&mut m, 8).is_empty());
    assert_eq!(m.peek(DMA + 4, Word), Some(0x80004000));
    assert_eq!(m.interrupt(), Some(10));
    assert_eq!(m.peek(DMA + 44, Word), Some(1));
}
