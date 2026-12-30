use can::{Channel, Frame, Outcome, Sender, Traffic, Transmission};
use obdx_ft::Adapter;

fn input(a: &mut Adapter, ms: u64, bytes: &[u8]) -> Vec<u8> {
    for chunk in bytes.chunks(2) {
        a.feed(chunk, ms);
    }
    a.drain_output()
}
fn packet(cmd: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![cmd];
    if matches!(cmd, 0x11 | 0x27 | 0x37 | 9) {
        v.push((data.len() >> 8) as u8);
    }
    v.push(data.len() as u8);
    v.extend_from_slice(data);
    let sum: u32 = v.iter().map(|x| u32::from(*x)).sum();
    v.push((255 - (sum % 256)) as u8);
    v
}
fn binary() -> Adapter {
    let mut a = Adapter::default();
    assert!(input(&mut a, 0, b"DXDP1\r").ends_with(b"OK\r\r>"));
    assert!(a.is_binary());
    assert_eq!(
        input(&mut a, 0, &packet(0x31, &[2, 1])),
        packet(0x41, &[2, 1])
    );
    a
}
fn reply(a: &mut Adapter, id: u16, data: &[u8], ms: u64) {
    let transfer = Transmission {
        ack: can::Acknowledgement::Dominant,
        start: ms * 64000,
        end: ms * 64000 + 12500,
        sender: Sender::Controller(3),
        rate: 500000,
        frame: Frame::new(id, data).unwrap(),
    };
    a.observe(
        Traffic {
            transfer,
            outcome: Outcome::Sent,
            channel: Channel::Can1,
            mailbox: Some(3),
            controller_hz: 500000,
        },
        ms,
    );
}
#[test]
fn elm_splits_commands_and_waits_for_real_peer_data() {
    let mut a = Adapter::default();
    assert_eq!(input(&mut a, 0, b"ATE0\r"), b"ATE0\rOK\r\r>");
    assert_eq!(
        input(&mut a, 0, b"ATH1\rATSH123\rATCRA456\r"),
        b"OK\r\r>OK\r\r>OK\r\r>"
    );
    assert!(input(&mut a, 1, b"558800\r").is_empty());
    let sent = a.drain_frames();
    assert_eq!(
        sent,
        [(
            Channel::Can1,
            500000,
            Frame::new(0x123, &[3, 0x55, 0x88, 0, 0, 0, 0, 0]).unwrap()
        )]
    );
    reply(&mut a, 0x457, &[2, 9, 8], 12);
    assert!(a.drain_output().is_empty());
    reply(&mut a, 0x456, &[2, 9, 8], 15);
    assert_eq!(a.drain_output(), b"456 09 08\r\r>");
}
#[test]
fn no_peer_response_is_not_a_positive_or_negative_ecu_reply() {
    let mut a = Adapter::default();
    input(&mut a, 20, b"ATE0\rATST05\r");
    assert!(input(&mut a, 30, b"1102\r").is_empty());
    a.advance(49);
    assert!(a.drain_output().is_empty());
    a.advance(50);
    assert_eq!(a.drain_output(), b"NO DATA\r\r>");
}
#[test]
fn dvi_validates_checksum_then_distinguishes_adapter_ack_and_response() {
    let mut a = binary();
    let p = packet(0x10, &[0, 0, 1, 0x23, 0x99]);
    let mut invalid = p.clone();
    invalid[6] ^= 1;
    assert_eq!(input(&mut a, 0, &invalid), packet(0x7f, &[0x10, 4]));
    assert!(a.drain_frames().is_empty());
    assert_eq!(input(&mut a, 1, &p), [0x20, 1, 0, 0xde]);
    assert_eq!(a.drain_frames()[0].2.id(), 0x123);
    reply(&mut a, 0x456, &[1, 0x78], 3);
    assert_eq!(a.drain_output(), packet(8, &[0, 0, 4, 0x56, 0x78]));
}
#[test]
fn raw_pass_and_block_filters_are_client_selected_and_reversible() {
    let mut a = binary();
    input(&mut a, 0, &packet(0x34, &[11, 0]));
    let mut f = vec![0, 2, 0, 0, 1, 0, 0, 5, 0, 0, 0, 7, 0, 0, 0, 0, 0];
    assert_eq!(input(&mut a, 0, &packet(0x34, &f)), packet(0x44, &f));
    assert_eq!(
        input(&mut a, 0, &packet(0x34, &[0, 2, 0])),
        packet(0x44, &f)
    );
    f[1] = 3;
    f[3] = 2;
    f[8] = 0x55;
    f[12] = 255;
    input(&mut a, 0, &packet(0x34, &f));
    for id in [0x333, 0x555, 0x522] {
        reply(&mut a, id, &[4, 5], 1);
    }
    assert_eq!(a.drain_output(), packet(8, &[0, 0, 5, 0x22, 4, 5]));
    input(&mut a, 2, &packet(0x34, &[0x24]));
    reply(&mut a, 0x555, &[4, 5], 3);
    assert_eq!(a.drain_output(), packet(8, &[0, 0, 5, 0x55, 4, 5]));
}
#[test]
fn flow_control_and_multi_frame_data_are_separate_wire_events() {
    let mut a = binary();
    let filter = [0, 3, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
    input(&mut a, 0, &packet(0x34, &filter));
    reply(&mut a, 0x456, &[0x10, 10, 1, 2, 3, 4, 5, 6], 1);
    assert_eq!(a.drain_frames()[0].2.data(), [0x30, 0, 0, 0, 0, 0, 0, 0]);
    assert!(a.drain_output().is_empty());
    reply(&mut a, 0x456, &[0x21, 7, 8, 9, 10, 0, 0, 0], 2);
    assert_eq!(
        a.drain_output(),
        packet(8, &[0, 0, 4, 0x56, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
    );
}
#[test]
fn transmit_waits_for_peer_and_obeys_separation_and_block_size() {
    let mut a = binary();
    let mut data = vec![0, 0, 1, 0x23];
    data.extend(0u8..28);
    input(&mut a, 0, &packet(0x11, &data));
    assert_eq!(a.drain_frames()[0].2.data(), [0x10, 28, 0, 1, 2, 3, 4, 5]);
    a.advance(3);
    assert!(a.drain_frames().is_empty());
    reply(&mut a, 0x12b, &[0x30, 2, 5], 5);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x21);
    a.advance(9);
    assert!(a.drain_frames().is_empty());
    a.advance(10);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x22);
    a.advance(34);
    assert!(a.drain_frames().is_empty());
    reply(&mut a, 0x12b, &[0x30, 0, 5], 35);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x23);
    a.advance(40);
    assert_eq!(a.drain_frames()[0].2.data()[0], 0x24);
}
#[test]
fn adapter_reset_works_from_either_mode_and_clears_transport() {
    let mut a = binary();
    for _ in 0..2 {
        let result = input(&mut a, 10, &[0x25, 0, 0xda]);
        assert!(result.ends_with(b"ELM327 v1.4\r\r>"));
        assert!(!a.is_binary());
    }
    assert!(input(&mut a, 11, b"ATI\r").starts_with(b"ATI\r"));
}
#[test]
fn malformed_text_does_not_leak_partial_can_data() {
    let mut a = Adapter::default();
    let mut s = vec![b'0'; 16385];
    s.push(13);
    assert_eq!(input(&mut a, 0, &s), b"?\r\r>");
    assert!(a.drain_frames().is_empty());
}

#[test]
fn changing_network_disables_sending_until_the_client_reenables_it() {
    let mut a = binary();
    let change = packet(0x31, &[1, 4]);
    let raw = packet(0x10, &[0, 0, 1, 0x11, 5]);
    assert_eq!(input(&mut a, 0, &change), packet(0x41, &[1, 4]));
    assert_eq!(a.channel(), Channel::Can0);
    assert_eq!(a.rate(), 125000);
    assert_eq!(input(&mut a, 1, &raw), packet(0x7f, &[0x10, 7]));
    assert!(a.drain_frames().is_empty());
    input(&mut a, 2, &packet(0x31, &[2, 1]));
    input(&mut a, 3, &raw);
    assert_eq!(a.drain_frames()[0].0, Channel::Can0);
}
#[test]
fn fragmented_binary_echo_preserves_large_payload_and_recovers_after_incorrect_checksum() {
    let mut a = binary();
    let mut data = vec![1];
    data.extend((0..900).map(|i| i as u8));
    let bytes = packet(0x27, &data);
    let mut bad = bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(input(&mut a, 1, &bad), packet(0x7f, &[0x27, 4]));
    assert_eq!(input(&mut a, 2, &bytes), packet(0x37, &data));
}

#[test]
fn a_host_can_wire_the_second_connector_pair_to_can1_without_changing_the_rate() {
    use obdx_ft::Wiring;
    let mut a = Adapter::with_wiring(Wiring {
        pins_6_14: Channel::Can0,
        pins_3_11: Channel::Can1,
    });
    assert_eq!(a.channel(), Channel::Can0);
    input(&mut a, 0, b"DXDP1\r");
    input(&mut a, 0, &packet(0x31, &[1, 4]));
    assert_eq!((a.channel(), a.rate()), (Channel::Can1, 125_000));
    assert!(a.uses_pins_3_11());
    input(&mut a, 0, &packet(0x34, &[0x15, 6]));
    input(&mut a, 0, &packet(0x31, &[2, 1]));
    assert_eq!((a.channel(), a.rate()), (Channel::Can1, 500_000));
    let payload = packet(0x10, &[0, 0, 0x01, 0x23, 0x77]);
    input(&mut a, 1, &payload);
    // The pin routing holds for any identifier, and a later host command
    // must not move the transfer already queued for the previous pair.
    input(&mut a, 1, &packet(0x31, &[1, 2]));
    input(&mut a, 1, &packet(0x31, &[2, 1]));
    input(&mut a, 1, &payload);
    let frames = a.drain_frames();
    assert_eq!(frames.len(), 2);
    assert_eq!((frames[0].0, frames[0].1), (Channel::Can1, 500_000));
    assert_eq!(frames[1].0, Channel::Can0);
    assert_eq!(frames[0].2, frames[1].2);
    reply(&mut a, 0x321, &[2, 1, 2], 3);
    assert!(a.drain_output().is_empty());
    input(&mut a, 4, &packet(0x25, &[]));
    assert!(!a.is_binary());
    assert_eq!(a.channel(), Channel::Can0);
    input(&mut a, 5, b"DXDP1\r");
    input(&mut a, 5, &packet(0x31, &[1, 4]));
    assert_eq!(a.channel(), Channel::Can1);
}

#[test]
fn dvi_flow_control_stays_on_the_selected_wire_and_drops_partial_data_on_rate_change() {
    let mut a = Adapter::with_wiring(obdx_ft::Wiring {
        pins_3_11: Channel::Can1,
        ..Default::default()
    });
    input(&mut a, 0, b"DXDP1\r");
    input(&mut a, 0, &packet(0x31, &[1, 4]));
    input(&mut a, 0, &packet(0x34, &[0x15, 6]));
    input(&mut a, 0, &packet(0x31, &[2, 1]));
    let filter = [0, 3, 0, 1, 1, 0, 0, 4, 0x56, 0, 0, 7, 0xff, 0, 0, 1, 0x23];
    input(&mut a, 0, &packet(0x34, &filter));
    reply(&mut a, 0x456, &[0x10, 10, 1, 2, 3, 4, 5, 6], 1);
    let frames = a.drain_frames();
    assert_eq!(frames.len(), 1);
    assert_eq!(
        (frames[0].0, frames[0].1, frames[0].2.id()),
        (Channel::Can1, 500000, 0x123)
    );
    input(&mut a, 2, &packet(0x34, &[0x15, 0]));
    input(&mut a, 2, &packet(0x34, &[0x15, 6]));
    reply(&mut a, 0x456, &[0x21, 7, 8, 9, 10], 3);
    assert!(a.drain_output().is_empty());
    reply(&mut a, 0x456, &[2, 9, 8], 4);
    assert_eq!(a.drain_output(), packet(8, &[0, 0, 4, 0x56, 9, 8]));
}
