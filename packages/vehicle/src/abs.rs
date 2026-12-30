use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn brakes(&self, phase: u8) -> Option<Frame> {
        let zero = (17900 + 17) / 35;
        Some(match phase {
            12 | 32 => sample(0x3c3, 8, 0, 0),
            13 => sample(0x416, 7, u32::from(self.brake_warning) << 21, 0),
            19 | 39 => sample(0x76, 7, (zero << 3) | (zero >> 7), (zero & 127) << 25),
            _ => return None,
        })
    }
}
