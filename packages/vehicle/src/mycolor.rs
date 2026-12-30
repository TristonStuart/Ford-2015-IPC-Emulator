//! Passive FR33 illumination requests on the virtual CAN wire. This
//! module does not transmit, acknowledge, or change any vehicle input.
use can::{Channel, Outcome, Sender, Traffic};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Off,
    Preset(u8),
    Custom([u8; 3]),
    Unknown,
}

impl Choice {
    fn decode(custom: bool, preset: u8, levels: [u8; 3]) -> Self {
        // Both fields may retain previous values. Only the selector tells
        // us which one is current, including after disabling ambient light.
        if custom {
            if levels.iter().all(|level| (1..=5).contains(level)) {
                Self::Custom(levels)
            } else {
                Self::Unknown
            }
        } else {
            match preset {
                0 => Self::Off,
                1..=7 => Self::Preset(preset),
                _ => Self::Unknown,
            }
        }
    }
}

/// Last successfully transmitted IPC request, independent of the dial
/// drivers. The three custom levels are in red, green, blue order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MyColor {
    pub tick: u64,
    pub ambient: Choice,
    pub low: bool,
    pub gauge: Choice,
}
impl MyColor {
    // [OBSERVER COLOR-01] Inferred from paired AJ captures while changing
    // one wheel selection at a time. Interpret only the IPC's completed
    // standard CAN1 0x3C8 data frames. This is not a CAN/diagnostic filter.
    pub fn from_traffic(entry: &Traffic) -> Option<Self> {
        let tx = entry.transfer;
        let frame = tx.frame;
        if entry.channel != Channel::Can1
            || entry.outcome != Outcome::Sent
            || !matches!(tx.sender, Sender::Controller(_))
            || frame.is_extended()
            || frame.is_remote()
            || frame.id() != 0x3c8
            || frame.dlc() != 8
        {
            return None;
        }
        let [a, rg, preset, g, bg, red, _, _] = frame.padded();
        Some(Self {
            tick: tx.end,
            ambient: Choice::decode(a & 0x40 != 0, preset >> 4, [rg & 15, rg >> 4, (a >> 2) & 7]),
            low: a & 2 != 0,
            gauge: Choice::decode(g & 1 != 0, red & 15, [red >> 4, bg & 15, bg >> 4]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use can::{Acknowledgement, Frame, Transmission};

    fn sent(bytes: [u8; 8]) -> Traffic {
        Traffic {
            channel: Channel::Can1,
            transfer: Transmission {
                ack: Acknowledgement::Dominant,
                start: 1,
                end: 42,
                frame: Frame::new(0x3c8, &bytes).unwrap(),
                sender: Sender::Controller(4),
                rate: 500_000,
            },
            outcome: Outcome::Sent,
            mailbox: None,
            controller_hz: 500_000,
        }
    }

    #[test]
    fn both_selectors_ignore_stale_values_in_the_inactive_field() {
        for preset in 0..8 {
            let x = MyColor::from_traffic(&sent([
                0x14,
                0x34,
                preset << 4,
                0,
                0x51,
                0x20 | preset,
                0,
                0,
            ]))
            .unwrap();
            let expected = if preset == 0 {
                Choice::Off
            } else {
                Choice::Preset(preset)
            };
            assert_eq!(
                (x.ambient, x.gauge, x.tick, x.low),
                (expected, expected, 42, false)
            );
        }
        let x = MyColor::from_traffic(&sent([0x52, 0x32, 0, 1, 0x21, 0x57, 0, 0])).unwrap();
        assert!(x.low);
        assert_eq!(x.ambient, Choice::Custom([2, 3, 4]));
        assert_eq!(x.gauge, Choice::Custom([5, 1, 2]));
        let x = MyColor::from_traffic(&sent([0x40, 0, 0x50, 0, 0, 9, 0, 0])).unwrap();
        assert_eq!(x.ambient, Choice::Unknown);
        assert_eq!(x.gauge, Choice::Unknown);
    }

    #[test]
    fn a_failed_attempt_or_an_external_sender_never_lights_the_cabin() {
        let mut t = sent([0; 8]);
        for failed in [
            Outcome::BitError,
            Outcome::MissingAck,
            Outcome::Loopback,
            Outcome::Received,
        ] {
            t.outcome = failed;
            assert_eq!(MyColor::from_traffic(&t), None);
        }
        t.outcome = Outcome::Sent;
        for sender in [Sender::Vehicle, Sender::Adapter, Sender::Recorded] {
            t.transfer.sender = sender;
            assert_eq!(MyColor::from_traffic(&t), None);
        }
        t.transfer.sender = Sender::Controller(0);
        t.channel = Channel::Can0;
        assert_eq!(MyColor::from_traffic(&t), None);
        t.channel = Channel::Can1;
        for invalid in [
            Frame::extended(0x3c8, &[0; 8]).unwrap(),
            Frame::new(0x3c8, &[0; 7]).unwrap(),
            Frame::new(0x3c9, &[0; 8]).unwrap(),
            Frame::remote(0x3c8, false, 8).unwrap(),
        ] {
            t.transfer.frame = invalid;
            assert_eq!(MyColor::from_traffic(&t), None);
        }
    }
}
