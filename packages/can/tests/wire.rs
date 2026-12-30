use can::{Frame, FrameError, Sender, Wire};

#[test]
fn classic_limits_and_remote_length() {
    assert_eq!(
        Frame::extended(0x20000000, &[]),
        Err(FrameError::Identifier)
    );
    assert_eq!(Frame::new(2048, &[]), Err(FrameError::Identifier));
    assert_eq!(Frame::new(0, &[0; 9]), Err(FrameError::Length));
    assert_eq!(Frame::remote(2, false, 9), Err(FrameError::Length));
    let remote = Frame::remote(0x123, false, 8).unwrap();
    assert!(remote.is_remote());
    assert!(remote.data().is_empty());
    assert_eq!(remote.dlc(), 8);
}
#[test]
fn lengths_match_independent_long_division_and_stuffing_vectors() {
    // Expected lengths include EOF and exclude the three intermission bits.
    for (f, n) in [
        (Frame::new(0, &[]), 50),
        (Frame::new(0x123, &[1, 2, 3]), 72),
        (Frame::new(0x123, &[0; 8]), 122),
        (Frame::new(0x321, &[0x55; 8]), 108),
        (Frame::extended(0x1aa0d00, &[1, 2, 3, 4, 5, 6, 7, 8]), 140),
        (Frame::remote(0x123, false, 8), 45),
    ] {
        assert_eq!(f.unwrap().wire_bits(), n);
    }
}
#[test]
fn arbitration_respects_format_and_remote_request_bits() {
    let base = 0x123;
    let frames = [
        Frame::new(0x122, &[]).unwrap(),
        Frame::new(base, &[]).unwrap(),
        Frame::remote(base.into(), false, 2).unwrap(),
        Frame::extended(u32::from(base) << 18, &[]).unwrap(),
        Frame::remote(u32::from(base) << 18, true, 2).unwrap(),
        Frame::extended((u32::from(base) << 18) + 1, &[]).unwrap(),
        Frame::new(0x124, &[]).unwrap(),
    ];
    assert!(
        frames
            .windows(2)
            .all(|p| p[0].arbitration_key() < p[1].arbitration_key())
    );
}
#[test]
fn losing_nodes_retry_after_intermission_with_no_overlap() {
    let mut link = Wire::new(64_000_000, 500_000);
    let f = Frame::new(0x123, &[1, 2, 3]).unwrap();
    let high = Frame::new(0x122, &[]).unwrap();
    link.queue(can::Node::Adapter, f);
    let tx = link.start(3, Some((12, high))).unwrap();
    assert_eq!(tx.frame, high);
    assert_eq!(link.pending(), 1);
    assert_eq!(link.release(tx.end - 1), None);
    assert!(!link.set_rate(250_000));
    assert_eq!(link.release(tx.end), Some(tx));
    assert_eq!(link.start(tx.end + 383, None), None);
    let tx2 = link.start(tx.end + 384, None).unwrap();
    assert_eq!(tx2.sender, Sender::Adapter);
    assert_eq!(tx2.end - tx2.start, 72 * 128);
    assert_eq!(tx2.frame, f);
    assert_eq!(link.pending(), 0);
}

#[test]
fn transmitter_feedback_error_matches_the_stuffed_control_prefix_for_all_formats() {
    use can::Acknowledgement;
    let data = [0xa5; 8];
    for frame in [
        Frame::new(0, &data).unwrap(),
        Frame::extended(0x1fff_ffff, &data).unwrap(),
        Frame::remote(0x7ff, false, 2).unwrap(),
        Frame::remote(0x13, true, 8).unwrap(),
    ] {
        let n = usize::from(frame.control_sample());
        let expected = frame.wire_levels();
        assert!(!expected[n - 1]);
        for passive in [true, false] {
            let mut wire = Wire::new(64_000_000, 500_000);
            let tx = wire
                .start_with_ack(
                    13,
                    Some((2, frame)),
                    500_000,
                    Acknowledgement::ControlBitError { passive },
                )
                .unwrap();
            let levels = tx.wire_levels();
            assert_eq!(levels.len(), n + 14);
            assert_eq!(&levels[..n - 1], &expected[..n - 1]);
            assert!(levels[n - 1]);
            assert_eq!(&levels[n..n + 6], &[passive; 6]);
            assert_eq!(tx.end, 13 + levels.len() as u64 * 128);
            assert_eq!(tx.error_time(64_000_000), Some(13 + n as u64 * 128));
            assert_eq!(wire.next_idle(), tx.end + 3 * 128)
        }
    }
}
