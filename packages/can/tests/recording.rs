//! Compact, synthetic logs. No vehicle recordings.
use can::{
    Channel::*,
    Frame, Node, Recording, Sender, Wire,
    recording::{Format, HEADER},
};
const HZ: u64 = 64_000_000;

fn report(rows: &str) -> Recording {
    Recording::parse(format!("{HEADER}\n{rows}").as_bytes(), HZ).unwrap()
}

#[test]
fn declared_ipc_outputs_are_counted_and_cannot_return_as_inputs() {
    let capture = report(
        "1,12000,1,vehicle,500000,0,0x25,standard,0,0,,,Inactive\n\
         83,253,0,ipc,500000,500000,0x25,extended,0,1,01,2,Sent\n\
         60000,90000,1,adapter,500000,500000,0x25,extended,1,5,,3,Received\n\
         1,80000,0,recorded,125000,0,0x25,standard,0,3,0001ff,,Inactive",
    );
    assert_eq!(capture.format, Format::Report);
    assert_eq!((capture.len(), capture.excluded_ipc), (3, 1));
    assert_eq!(capture.samples(Can0)[0].frame.data(), [0, 1, 255]);
    assert_eq!(
        capture.samples(Can1)[1].frame,
        Frame::remote(0x25, true, 5).unwrap()
    );
    assert_eq!(capture.samples(Can1)[0].source, Node::Vehicle);
    assert_eq!(capture.samples(Can1)[1].source, Node::Adapter);
    assert_eq!(capture.rate(Can0), Some(125000));
    assert_eq!(capture.rate(Can1), Some(500000));
    assert!(capture.clone().route(Can1).is_err());
}
#[test]
fn compact_log_preserves_small_extended_ids_remote_length_and_relative_submicrosecond_time() {
    let data=b"# saved sample\r\n(1800000000.999999900) can0 001#bca0\r\n(1800000001.0) vcan1 00000001#R4\n(1800000001.000001900) vcan0 123#R\n";
    let c = Recording::parse(&data[..], HZ).unwrap();
    assert_eq!(c.format, Format::Candump);
    assert_eq!(c.samples(Can0)[0].tick, 0);
    assert_eq!(c.samples(Can1)[0].tick, 6);
    assert_eq!(c.samples(Can0)[1].tick, 128);
    assert_eq!(
        c.samples(Can0)[0].frame,
        Frame::new(1, &[0xbc, 0xa0]).unwrap()
    );
    assert_eq!(
        c.samples(Can0)[1].frame,
        Frame::remote(0x123, false, 0).unwrap()
    );
    assert_eq!(c.samples(Can1)[0].frame, Frame::remote(1, true, 4).unwrap());
}
#[test]
fn file_times_enter_real_arbitration_and_playback_can_be_cloned_mid_run() {
    let mut c = Recording::parse(
        &b"(0.0) can0 456#11\n(0.0) can0 111#22\n(0.001) can0 333#33"[..],
        HZ,
    )
    .unwrap();
    c.route(Can1).unwrap();
    assert!(c.samples(Can0).is_empty());
    let mut wire = Wire::new(HZ, 500000);
    wire.set_playback(c.playback(Can1, 700));
    assert_eq!(wire.next_release(), 700);
    assert_eq!(wire.start(699, None), None);
    let first = wire.start(700, None).unwrap();
    assert_eq!(first.frame.id(), 0x111);
    assert_eq!(first.sender, Sender::Recorded);
    assert_eq!(wire.playback().released(), 2);
    let mut clone = wire.clone();
    for w in [&mut wire, &mut clone] {
        assert_eq!(w.release(first.end), Some(first));
        let at = w.next_idle();
        assert_eq!(at, first.end + 384);
        let winner = w.start(at, Some((3, Frame::new(2, &[]).unwrap()))).unwrap();
        assert_eq!(winner.sender, Sender::Controller(3));
        w.release(winner.end);
        let f = w.start(w.next_idle(), None).unwrap();
        assert_eq!(f.frame.id(), 0x456);
        w.release(f.end);
        assert_eq!(w.next_release(), 64700);
        assert_eq!(w.start(64700, None).unwrap().frame.id(), 0x333);
        assert_eq!(w.next_release(), u64::MAX);
    }
}
#[test]
fn malformed_records_fail_at_the_offending_line_instead_of_dropping_a_frame() {
    for bad in [
        "(2.0) can0 700##0011",
        "(2.2) can0 888#",
        "(1.0) can0 777#",
        "(2.1) net 100#",
        "(2.00) can0 20000000#77",
        "(2.0) can0 101#12a",
        "(2.0) can0 123#R9",
        "(2.2) can0 100#🦀",
        "(2.1) can0 123#FF extra",
        "(2.1) can0 200#000102030405060708",
    ] {
        let data = format!("(2.0) can0 123#00\n{bad}\n");
        assert_eq!(Recording::parse(data.as_bytes(), HZ).unwrap_err().line, 2);
    }
    let valid = "10,1000,1,vehicle,500000,0,0x321,standard,0,1,12,,Inactive";
    for bad in [
        "10,11",
        "2,200,1,recorded,500000,0,0x321,standard,0,0,,,Inactive",
        "11,12,1,ipc,500000,0,0x321,standard,0,3,0001,,Sent",
        "20,21,1,vehicle,125000,0,0x321,standard,0,1,ff,,Inactive",
        "11,12,1,recorded,500000,0,0x321,standard,1,3,FF,,Sent",
    ] {
        let data = format!("{HEADER}\n{valid}\n{bad}");
        assert_eq!(Recording::parse(data.as_bytes(), HZ).unwrap_err().line, 3)
    }
    assert!(Recording::parse("# empty".as_bytes(), HZ).is_err());
    assert!(Recording::parse(b"(0.0) can0 321#".as_slice(), 0).is_err())
}
