use full_emulator::{Bench, session, synthetic};
use images::{Boot, Encoding, ImageSet, Slot};
use ipc_core::{Channel, Coverage, Frame, Machine, Node};
use vehicle::Vehicle;

fn make(input: &ImageSet) -> Bench {
    let mut b = Bench::new(Machine::new(input, Boot::Reset, Coverage::Strict).unwrap());
    b.vehicle = Some(Vehicle::default());
    b
}
fn packets(data: &[u8]) -> Vec<(&str, &[u8])> {
    let mut out = vec![];
    let mut rest = data;
    while !rest.is_empty() {
        let n = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        let h = std::str::from_utf8(&rest[4..4 + n]).unwrap();
        assert!(h.starts_with("IPC1 "));
        let pixels = h
            .split_ascii_whitespace()
            .find_map(|s| s.strip_prefix("pixels="))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let end = 4 + n + pixels;
        out.push((h, &rest[4 + n..end]));
        rest = &rest[end..];
    }
    out
}
#[test]
fn session_accepts_inputs_and_only_emits_new_scans_unless_asked() {
    let script = b"set rpm 1000\nrun 0\nrun 21\nrun 0\nlcd\nstep 1\nquit\n";
    let mut report = Vec::new();
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let samples = packets(&report);
    assert_eq!(samples.len(), 4);
    assert!(samples[0].1.is_empty());
    assert_eq!(samples[1].1.len(), 480 * 272 * 4);
    assert!(samples[1].0.contains("Vehicle"));
    assert!(samples[2].1.is_empty());
    assert_eq!(samples[3].1, samples[1].1);
    assert_ne!(samples[2].0, samples[3].0);
}
#[test]
fn checkpoint_restores_a_pending_wire_keyboard_and_display_exactly() {
    let mut report = Vec::new();
    let script=b"run 20\ntap ok\nsend 0 s 123 0405\nsave\nrun 147\nset rpm 5500\nrun 50\nrestore\nrun 147\nquit\n";
    session::serve(make(&synthetic::pattern()), script.as_slice(), &mut report).unwrap();
    let samples = packets(&report);
    assert_eq!(samples[1], samples[3]);
    assert!(samples[1].0.contains("Adapter 123 S 2 0405"));
    assert_ne!(samples[1], samples[2]);
}
#[test]
fn machine_clones_share_only_immutable_images() {
    let mut images = synthetic::pattern();
    images
        .put(Slot::Eeprom(Encoding::Physical), &[0x42; 2048])
        .unwrap();
    let mut a = make(&images);
    let mut b = a.clone();
    a.machine.drive_pin(8, true);
    a.machine.enqueue(
        Channel::Can0,
        Node::Adapter,
        Frame::new(33, &[1, 2]).unwrap(),
    );
    a.traffic = Some(Vec::new());
    b.traffic = Some(Vec::new());
    for session in [&mut a, &mut b] {
        session.run_ms(16).unwrap();
    }
    assert_ne!(a.traffic, b.traffic);
    assert_eq!(a.display, b.display);
}
#[test]
fn invalid_input_fails_explicitly() {
    for line in [
        "send 0 s 800 AA",
        "send 2 x 1 FF",
        "send 0 s 12 0",
        "set pcm 2",
        "tap invalid",
        "restore",
        "analog 42 22",
    ] {
        let mut out = Vec::new();
        assert!(session::serve(make(&synthetic::pattern()), line.as_bytes(), &mut out).is_err());
    }
}
