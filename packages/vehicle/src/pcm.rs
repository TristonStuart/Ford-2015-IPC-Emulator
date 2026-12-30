use crate::gauges::encode_celsius;
use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub(super) fn pcm(&self, phase: u8, ms: u64) -> Option<Frame> {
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
        Some(match phase {
            1 | 21 => sample(0x204, 5, 0x40 | (rpm >> 8), rpm << 24),
            2 | 22 => sample(
                0x202,
                8,
                if self.ignition && rpm == 0 && speed == 0 && !self.pedal {
                    0x60000000
                } else {
                    0
                },
                0x40000000 | speed,
            ),
            3 | 23 => {
                let temperatures = self.temperatures();
                sample(
                    0x156,
                    8,
                    (encode_celsius(temperatures.coolant_c) << 24)
                        | (encode_celsius(temperatures.engine_oil_c) << 16),
                    0x03000000,
                )
            }
            6 | 26 => sample(
                0x421,
                8,
                (self.mil_request(ms) << 26) | self.gauges.requests(),
                0,
            ),
            7 | 27 => sample(
                0x179,
                8,
                0,
                (100 << 25)
                    | ((self.network.distance / 72_000).min(254) as u32) << 16
                    | (self.network.fuel / 9_000_000) as u32,
            ),
            15 => sample(0x14c, 8, 1, 0),
            35 => sample(0x46a, 6, 8 | (u32::from(self.stability_off) << 14), 0),
            16 => sample(
                0x43e,
                8,
                self.afr_tenths.into(),
                (encode_celsius(self.temperatures().cylinder_head_c) << 24)
                    | (self.gauges.pressure_field() << 11),
            ),
            17 => sample(
                0x42d,
                7,
                (((i32::from(self.intake_c) + 128).clamp(0, 255) as u32) * 4) << 8,
                0,
            ),
            18 => sample(
                0x470,
                8,
                0x4000 | encode_celsius(self.temperatures().transmission_c),
                0,
            ),
            28 => sample(0x171, 3, 0x04000000 | (u32::from(self.gear() & 7) << 21), 0),
            _ => return None,
        })
    }
}
