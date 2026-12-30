use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn brakes(&self, phase: u8) -> Option<Frame> {
        let acceleration = |x: i16| ((17900 + i32::from(x) * 98 + 17) / 35).clamp(0, 1023) as u32;
        let lat = acceleration(self.lateral_centi_g);
        let lon = acceleration(self.longitudinal_centi_g);
        Some(match phase {
            12 | 32 => sample(
                0x3c3,
                8,
                (u32::from(self.park_brake) << 2) | (u32::from(self.high_beam) << 25),
                0,
            ),
            13 => sample(
                0x416,
                7,
                u32::from(self.brake_warning) << 21,
                (u32::from(self.abs_fault) << 14) | (u32::from(self.slip) << 17),
            ),
            19 | 39 => sample(0x76, 7, (lat << 3) | (lon >> 7), (lon & 127) << 25),
            _ => return None,
        })
    }
}
