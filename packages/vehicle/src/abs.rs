use crate::{Vehicle, sample};
use can::Frame;
/// [ASSUMPTION VEH-09] The cluster consumes a speed estimate
/// separately from the powertrain road speed. A zero reading with a
/// healthy status is distinct from a missing estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsInputs {
    /// Hundredths of km/h. None follows the virtual road speed.
    pub ground_speed: Option<u16>,
    pub speed_status: bool,
    pub pedal_status: bool,
}
impl Default for AbsInputs {
    fn default() -> Self {
        Self {
            ground_speed: None,
            speed_status: true,
            pedal_status: true,
        }
    }
}
impl Vehicle {
    pub fn ground_speed(&self) -> u16 {
        if self.ignition {
            self.abs.ground_speed.unwrap_or(self.speed_centi_kph)
        } else {
            0
        }
    }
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
            // [ASSUMPTION VEH-09] AJ accepts the status at byte 2
            // bit 5 and the big-endian estimate at bytes 5 and 6. The
            // acceleration channels occupy separate ten-bit fields.
            19 | 39 => sample(
                0x76,
                7,
                (u32::from(self.abs.speed_status) << 13) | (lat << 3) | (lon >> 7),
                ((lon & 127) << 25) | (u32::from(self.ground_speed()) << 8),
            ),
            // [ASSUMPTION VEH-10] Group the pedal switch with ABS on
            // this virtual car. Sender and period are unverified. A
            // missing status, a released pedal and a pressed pedal
            // are distinguishable independently of the warning lamp.
            33 => sample(
                0x108,
                8,
                u32::from(self.abs.pedal_status) << 18,
                if self.pedal { 2 << 30 } else { 1 << 30 },
            ),
            _ => return None,
        })
    }
}
