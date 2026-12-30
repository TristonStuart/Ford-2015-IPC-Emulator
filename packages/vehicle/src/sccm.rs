use crate::{Vehicle, sample};
use can::Frame;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Up = 8,
    Down = 1,
    Left = 2,
    Right = 4,
    Ok = 16,
}
impl Vehicle {
    pub(super) fn steering(&self, phase: u8) -> Option<Frame> {
        match phase {
            4 | 24 => Some(sample(0x77, 8, 0x20000000, 0)),
            10 | 30 => Some(sample(
                0x81,
                2,
                self.button.map_or(0, |b| (b as u32) << 24),
                0,
            )),
            _ => None,
        }
    }
}
