//! Synthetic serial client and CAN peer for the adapter integration tests.
use can::{Channel, Frame, Outcome, Sender, Traffic, Transmission};
use obdx_ft::Adapter;

pub fn input(a: &mut Adapter, ms: u64, bytes: &[u8]) -> Vec<u8> {
    for chunk in bytes.chunks(2) {
        a.feed(chunk, ms);
    }
    a.drain_output()
}
pub fn packet(cmd: u8, data: &[u8]) -> Vec<u8> {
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
pub fn binary() -> Adapter {
    let mut a = Adapter::default();
    assert!(input(&mut a, 0, b"DXDP1\r").ends_with(b"OK\r\r>"));
    assert!(a.is_binary());
    assert_eq!(
        input(&mut a, 0, &packet(0x31, &[2, 1])),
        packet(0x41, &[2, 1])
    );
    a
}
pub fn reply(a: &mut Adapter, id: u16, data: &[u8], ms: u64) {
    observe(a, Frame::new(id, data).unwrap(), ms);
}
pub fn observe(a: &mut Adapter, frame: Frame, ms: u64) {
    let transfer = Transmission {
        ack: can::Acknowledgement::Dominant,
        start: ms * 64000,
        end: ms * 64000 + 12500,
        sender: Sender::Controller(3),
        rate: 500000,
        frame,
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
