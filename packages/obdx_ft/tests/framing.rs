mod support;
use can::{Channel, Frame};
use obdx_ft::Adapter;
use support::{binary, input, observe, packet, reply};

#[test]
fn ft_single_frame_keeps_received_length_and_padding_independent_of_tx_padding() {
    let mut a = binary();
    input(&mut a, 0, &packet(0x34, &[13, 0x55]));
    reply(&mut a, 0x728, &[2, 0x7e, 0, 0, 0, 0, 0, 0], 1);
    assert_eq!(
        a.drain_output(),
        [8, 12, 0, 0, 7, 0x28, 2, 0x7e, 0, 0, 0, 0, 0, 0, 0x3c]
    );
    input(&mut a, 1, &packet(0x34, &[14, 0]));
    for bytes in [
        &[2, 0x91, 0x10, 0xa5, 0x88, 0, 0, 0x21][..],
        &[2, 0x91, 0x10],
    ] {
        reply(&mut a, 0x456, bytes, 2);
        assert_eq!(
            a.drain_output(),
            packet(8, &[&[0, 0, 4, 0x56][..], bytes].concat())
        );
    }
}

#[test]
fn ft_multi_keeps_first_pci_and_uses_the_whole_body_for_short_and_long_lengths() {
    let mut a = binary();
    // Synthetic messages include zeros, PCI-looking bytes, multiple sequence
    // wraps and 12-bit lengths. Only the last CAN frame has non-data bytes.
    for len in [8usize, 9, 13, 27, 249, 250, 255, 256, 4095] {
        let pdu = (0..len).map(|n| n as u8).collect::<Vec<_>>();
        let pci = (0x1000 | len as u16).to_be_bytes();
        let first = [&pci[..], &pdu[..6]].concat();
        reply(&mut a, 0x456, &first, 1);
        for (index, chunk) in pdu[6..].chunks(7).enumerate() {
            assert!(a.drain_output().is_empty());
            let mut bytes = [0x5a; 8];
            bytes[0] = 0x20 | ((index + 1) & 15) as u8;
            bytes[1..=chunk.len()].copy_from_slice(chunk);
            reply(&mut a, 0x456, &bytes, 1);
        }
        let record = a.drain_output();
        let body = [&[0, 0, 4, 0x56][..], &pci, &pdu].concat();
        assert_eq!(record, packet(if len <= 249 { 8 } else { 9 }, &body));
        match len {
            27 => assert_eq!(&record[..8], [8, 0x21, 0, 0, 4, 0x56, 0x10, 0x1b]),
            249 => assert_eq!(&record[..2], [8, 0xff]),
            250 => assert_eq!(&record[..3], [9, 1, 0]),
            4095 => assert_eq!(&record[..9], [9, 0x10, 5, 0, 0, 4, 0x56, 0x1f, 0xff]),
            _ => {}
        }
    }
}

#[test]
fn ft_raw_frames_and_formatted_elm_data_keep_their_own_layout() {
    let first = [0x10, 8, 0x10, 2, 3, 4, 5, 6];
    let last = [0x21, 7, 8, 0x55, 0x55, 0x55, 0x55, 0x55];
    let mut a = binary();
    input(&mut a, 0, &packet(0x34, &[11, 0]));
    for bytes in [&first, &last] {
        reply(&mut a, 0x456, bytes, 1);
        assert_eq!(
            a.drain_output(),
            packet(8, &[&[0, 0, 4, 0x56][..], bytes].concat())
        );
    }
    assert!(a.drain_frames().is_empty());

    let mut a = Adapter::default();
    input(&mut a, 0, b"ATE0\rATSH123\rATCRA456\r");
    assert!(input(&mut a, 1, b"5555\r").is_empty());
    reply(&mut a, 0x456, &first, 2);
    assert!(a.drain_output().is_empty());
    reply(&mut a, 0x456, &last, 3);
    assert_eq!(a.drain_output(), b"10 02 03 04 05 06 07 08\r\r>");
}

#[test]
fn simultaneous_standard_and_extended_messages_keep_distinct_first_frames() {
    let mut a = binary();
    reply(&mut a, 0x456, &[0x10, 8, 1, 2, 3, 4, 5, 6], 1);
    observe(
        &mut a,
        Frame::extended(0x456, &[0x10, 9, 11, 12, 13, 14, 15, 16]).unwrap(),
        2,
    );
    observe(
        &mut a,
        Frame::extended(0x456, &[0x21, 17, 18, 19]).unwrap(),
        3,
    );
    reply(&mut a, 0x456, &[0x21, 7, 8], 4);
    let mut expected = packet(
        8,
        &[0, 0, 4, 0x56, 0x10, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19],
    );
    expected.extend(packet(8, &[0, 0, 4, 0x56, 0x10, 8, 1, 2, 3, 4, 5, 6, 7, 8]));
    assert_eq!(a.drain_output(), expected);
}

#[test]
fn a_formatted_write_still_handles_flow_control_when_the_client_reads_raw_can() {
    let mut a = binary();
    input(&mut a, 0, &packet(0x34, &[11, 0]));
    input(
        &mut a,
        0,
        &packet(0x10, &[0, 0, 1, 0x23, 1, 2, 3, 4, 5, 6, 7, 8]),
    );
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x10);
    reply(&mut a, 0x12b, &[0x30, 0, 0], 2);
    assert_eq!(a.drain_output(), packet(8, &[0, 0, 1, 0x2b, 0x30, 0, 0]));
    let frames = a.drain_frames();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].2.data(), [0x21, 7, 8, 0, 0, 0, 0, 0]);
}

#[test]
fn a_flow_mapping_has_priority_over_guessing_the_reply_id_and_respects_spacing() {
    let mut a = binary();
    let filter = [0, 3, 0, 1, 1, 0, 0, 1, 0x2b, 0, 0, 7, 0xff, 0, 0, 1, 0x44];
    input(&mut a, 0, &packet(0x34, &filter));
    let filter = [0, 4, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
    input(&mut a, 0, &packet(0x34, &filter));
    let mut data = vec![0, 0, 1, 0x23];
    data.extend(0..26);
    input(&mut a, 0, &packet(0x10, &data));
    a.drain_frames();
    reply(&mut a, 0x12b, &[0x30, 0, 0], 1);
    assert!(a.drain_frames().is_empty());
    reply(&mut a, 0x456, &[0x31, 0, 0], 2);
    assert!(a.drain_frames().is_empty());
    reply(&mut a, 0x456, &[0x30, 1, 5], 3);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x21);
    reply(&mut a, 0x456, &[0x30, 0, 5], 4);
    assert!(a.drain_frames().is_empty());
    a.advance(8);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x22);
    // A second CTS in the middle of this block cannot accelerate the sender.
    reply(&mut a, 0x456, &[0x30, 0, 0], 9);
    assert!(a.drain_frames().is_empty());
    a.advance(13);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x23);
}

#[test]
fn a_finite_receive_block_renews_flow_only_while_data_remain() {
    for binary_mode in [true, false] {
        let mut a = if binary_mode {
            let mut a = binary();
            let filter = [0, 3, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
            input(&mut a, 0, &packet(0x34, &filter));
            input(&mut a, 0, &packet(0x34, &[9, 0x30, 2, 3]));
            a
        } else {
            let mut a = Adapter::default();
            input(
                &mut a,
                0,
                b"ATE0\rATSH123\rATCRA456\rATFCSD300203\rATFCSM1\r55\r",
            );
            a.drain_frames();
            a
        };
        let flow = (
            Channel::Can1,
            500000,
            Frame::new(0x123, &[0x30, 2, 3, 0, 0, 0, 0, 0]).unwrap(),
        );
        reply(&mut a, 0x456, &[0x10, 32, 1, 2, 3, 4, 5, 6], 1);
        assert_eq!(a.drain_frames(), [flow]);
        for seq in 1..=4 {
            reply(
                &mut a,
                0x456,
                &[0x20 | seq, 1, 2, 3, 4, 5, 6, 7],
                u64::from(seq) + 1,
            );
            if seq == 2 {
                assert_eq!(a.drain_frames(), [flow]);
            } else {
                assert!(a.drain_frames().is_empty());
            }
            assert_eq!(a.drain_output().is_empty(), seq != 4);
        }
    }
}

#[test]
fn incomplete_messages_cannot_leak_across_errors_or_receive_configuration_changes() {
    let mut a = binary();
    let mut ms = 0;
    for reason in [
        "sequence",
        "short",
        "timeout",
        "format",
        "filter",
        "replacement",
    ] {
        reply(&mut a, 0x456, &[0x10, 15, 1, 2, 3, 4, 5, 6], ms);
        ms += 1;
        match reason {
            "sequence" => reply(&mut a, 0x456, &[0x22, 1, 2], ms),
            "short" => reply(&mut a, 0x456, &[0x21, 1, 2], ms),
            "timeout" => ms += 1000,
            "format" => {
                input(&mut a, ms, &packet(0x34, &[11, 0]));
                input(&mut a, ms, &packet(0x34, &[11, 1]));
            }
            "filter" => {
                let filter = [0, 3, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
                input(&mut a, ms, &packet(0x34, &filter));
                input(&mut a, ms, &packet(0x34, &[0x24]));
            }
            _ => reply(&mut a, 0x456, &[0x10, 5, 1, 2, 3, 4, 5, 6], ms),
        }
        if reason != "short" {
            reply(&mut a, 0x456, &[0x21, 1, 2, 3, 4, 5, 6, 7], ms);
        }
        reply(&mut a, 0x456, &[0x22, 1, 2, 3, 4, 5, 6, 7], ms);
        assert!(a.drain_output().is_empty(), "{reason}");
        reply(&mut a, 0x456, &[1, 0x42], ms);
        assert_eq!(a.drain_output(), packet(8, &[0, 0, 4, 0x56, 1, 0x42]));
    }
}

#[test]
fn editing_one_route_keeps_unrelated_receivers_intact() {
    let mut a = binary();
    let filter = [0, 3, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
    input(&mut a, 0, &packet(0x34, &filter));
    reply(&mut a, 0x456, &[0x10, 8, 1, 2, 3, 4, 5, 6], 1);
    assert_eq!(a.drain_frames()[0].2.id(), 0x123);
    let other = [0, 4, 0, 1, 1, 0, 0, 4, 0x57, 0, 0, 7, 0xff, 0, 0, 1, 0x24];
    input(&mut a, 2, &packet(0x34, &other));
    reply(&mut a, 0x457, &[0x10, 8, 9, 10, 11, 12, 13, 14], 3);
    assert_eq!(a.drain_frames()[0].2.id(), 0x124);
    let mut changed = other;
    changed[16] = 0x25;
    input(&mut a, 4, &packet(0x34, &changed));
    reply(&mut a, 0x457, &[0x21, 15, 16], 5);
    reply(&mut a, 0x456, &[0x21, 7, 8], 6);
    assert_eq!(
        a.drain_output(),
        packet(8, &[0, 0, 4, 0x56, 0x10, 8, 1, 2, 3, 4, 5, 6, 7, 8])
    );
}

#[test]
fn changing_transmit_format_cancels_a_waiting_write_but_keeps_the_inbound_chain() {
    let mut a = binary();
    let body = [0, 0, 1, 0x23, 1, 2, 3, 4, 5, 6, 7, 8];
    input(&mut a, 0, &packet(0x10, &body));
    assert_eq!(a.drain_frames().len(), 1);
    reply(&mut a, 0x456, &[0x10, 8, 1, 2, 3, 4, 5, 6], 1);
    input(&mut a, 2, &packet(0x34, &[15, 0]));
    reply(&mut a, 0x12b, &[0x30, 0, 0], 3);
    assert!(a.drain_frames().is_empty());
    reply(&mut a, 0x456, &[0x21, 7, 8], 4);
    assert_eq!(
        a.drain_output(),
        packet(8, &[0, 0, 4, 0x56, 0x10, 8, 1, 2, 3, 4, 5, 6, 7, 8])
    );
    input(&mut a, 5, &packet(0x10, &body));
    assert_eq!(a.drain_frames()[0].2.data(), &body[4..]);
}

#[test]
fn two_virtual_adapters_transfer_the_maximum_classic_message_in_finite_blocks() {
    let mut sender = binary();
    let mut receiver = binary();
    for (adapter, peer, local) in [(&mut sender, 0x28, 0x20), (&mut receiver, 0x20, 0x28)] {
        let filter = [0, 0, 0, 1, 1, 0, 0, 1, peer, 0, 0, 7, 0xff, 0, 0, 1, local];
        input(adapter, 0, &packet(0x34, &filter));
    }
    input(&mut receiver, 0, &packet(0x34, &[9, 0x30, 16, 1]));
    input(&mut sender, 0, &packet(0x34, &[13, 0xa5]));
    let payload: Vec<_> = (0..4095).map(|i| i as u8).collect();
    let body = [&[0, 0, 1, 0x20][..], &payload].concat();
    let write = packet(0x11, &body);
    assert_eq!(&write[..3], [0x11, 0x10, 3]);
    assert_eq!(input(&mut sender, 0, &write), [0x21, 1, 0, 0xdd]);

    // Cross-couple only the frame queues. Neither side can see the other
    // adapter's assembly state, clock or serial bytes.
    let mut sent = 0;
    let mut grants = 0;
    for ms in 0..=1000 {
        sender.advance(ms);
        for (channel, rate, frame) in sender.drain_frames() {
            assert_eq!((channel, rate, frame.id()), (Channel::Can1, 500000, 0x120));
            sent += 1;
            observe(&mut receiver, frame, ms);
        }
        for (channel, rate, frame) in receiver.drain_frames() {
            assert_eq!((channel, rate, frame.id()), (Channel::Can1, 500000, 0x128));
            assert_eq!(&frame.data()[..3], [0x30, 16, 1]);
            grants += 1;
            observe(&mut sender, frame, ms);
        }
    }
    assert_eq!((sent, grants), (586, 37));
    assert!(sender.drain_output().is_empty());
    let expected = [&[0, 0, 1, 0x20, 0x1f, 0xff][..], &payload].concat();
    assert_eq!(receiver.drain_output(), packet(9, &expected));
}
