use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn restraints(&self, phase: u8) -> Option<Frame> {
        (phase == 29).then(|| {
            sample(
                0x4c,
                4,
                (if self.belt { 1 << 22 } else { 2 << 22 }) | (u32::from(self.airbag_fault) << 30),
                0,
            )
        })
    }
}
