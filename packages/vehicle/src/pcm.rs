use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn pcm(&self, phase: u8) -> Option<Frame> {
        if !self.pcm_online {
            return None;
        }
        let (rpm, speed) = if self.ignition {
            (
                u32::from(self.rpm).div_ceil(2),
                u32::from(self.speed_centi_kph),
            )
        } else {
            (0, 0)
        };
        let coolant = (i32::from(self.coolant_c) + 60).clamp(0, 190) as u32;
        Some(match phase {
            1 | 21 => sample(0x204, 5, 0x40 | (rpm >> 8), rpm << 24),
            2 | 22 => sample(
                0x202,
                8,
                if self.ignition && rpm == 0 && speed == 0 {
                    0x60000000
                } else {
                    0
                },
                0x40000000 | speed,
            ),
            3 | 23 => sample(
                0x156,
                8,
                (coolant << 24) | ((coolant + 2) << 16),
                0x03000000,
            ),
            6 | 26 => sample(0x421, 8, u32::from(self.ignition && rpm == 0) << 26, 0),
            // [UNIMPLEMENTED VEH-02] Stationary trip and consumption samples.
            7 | 27 => sample(0x179, 8, 0, 100 << 25),
            15 => sample(0x14c, 8, 1, 0),
            35 => sample(0x46a, 6, 8, 0),
            16 => sample(0x43e, 8, 147, ((coolant + 5) << 24) | (0x814 << 11)),
            17 => sample(0x42d, 7, ((25 + 128) * 4) << 8, 0),
            18 => sample(0x470, 8, 0x4000 | coolant.saturating_sub(6), 0),
            28 => sample(
                0x171,
                3,
                0x04000000 | if speed > 0 { 3 << 21 } else { 0 },
                0,
            ),
            _ => return None,
        })
    }
}
