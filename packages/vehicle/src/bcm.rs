use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn bcm(&self, phase: u8) -> Option<Frame> {
        if !self.bcm_online {
            return None;
        }
        Some(match phase {
            0 | 20 => sample(0x3b3, 8, u32::from(self.ignition) << 30, 0),
            5 | 25 => sample(0x3b2, 8, 0, 0x10000000 | (u32::from(self.hood) << 3)),
            8 => sample(0x3b4, 6, 0x00111100, 0x20200000),
            9 => sample(0x42c, 7, 0x8000, 0),
            11 => sample(0x3b5, 8, (220 << 16) | 225, (230 << 16) | 235),
            14 => sample(0x3ab, 7, 0, u32::from(self.park_aid) << 30),
            31 => sample(
                0x38d,
                6,
                0,
                if self.ignition && self.rpm == 0 && self.speed_centi_kph == 0 {
                    0x60000000
                } else {
                    0
                },
            ),
            _ => return None,
        })
    }
}
