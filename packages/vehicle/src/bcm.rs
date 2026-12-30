use crate::{Vehicle, sample};
use can::Frame;
impl Vehicle {
    pub fn dimmer_request(&self) -> u8 {
        // [ASSUMPTION VEH-05] Retain the user's setting between
        // starts. When parked with all lights off the simulated BCM
        // sends zero, unless explicitly asked to hold the request.
        if self.ignition || self.parking || self.hold_dimmer {
            self.dimmer
        } else {
            0
        }
    }
    pub(super) fn bcm(&self, phase: u8, ms: u64) -> Option<Frame> {
        if !self.bcm_online {
            return None;
        }
        let turn = self.indicator(ms);
        let [lf, rf, lr, rr] = self.pressure_kpa.map(u32::from);
        let mut tires = if self.network.low.contains(&true) {
            0x34000000
        } else {
            0
        };
        for (i, low) in self.network.low.iter().enumerate() {
            tires |= (if *low { 2 } else { 1 }) << (20 - 4 * i);
        }
        Some(match phase {
            0 | 20 => sample(
                0x3b3,
                8,
                // [ASSUMPTION VEH-05] Byte 3 carries the panel
                // request. Send the raw input. The guest computes
                // brightness and color using its own calibration.
                u32::from(self.ignition) << 30
                    | u32::from(self.parking) << 26
                    | u32::from(self.dimmer_request()),
                0,
            ),
            5 | 25 => sample(
                0x3b2,
                8,
                0,
                0x10000000
                    | (u32::from(self.hood) << 3)
                    | u32::from(self.fog)
                    | (u32::from(self.driver) << 5)
                    | (u32::from(self.passenger) << 4)
                    | ((turn & 1) << 14)
                    | ((turn & 2) << 26),
            ),
            8 => sample(0x3b4, 6, tires, 0x20200000),
            9 => sample(0x42c, 7, if self.charging { 0x8000 } else { 0x18000 }, 0),
            11 => sample(0x3b5, 8, (lf << 16) | rf, (rr << 16) | lr),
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
