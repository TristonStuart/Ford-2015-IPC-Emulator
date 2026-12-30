//! Physical indicators are observations of routed pins. The vehicle model
//! never writes these outputs, and they do not affect processor execution.
use super::Board;
use e200::Width;

// [ASSUMPTION LAMP-01] Pin order and polarity from the development
// cluster. The airbag driver is active low. Other revisions need a new map.
pub const LAMPS: [(&str, u8, bool); 13] = [
    ("ABS", 103, true),
    ("brake", 22, true),
    ("engine", 29, true),
    ("airbag", 28, false),
    ("seatbelt", 21, true),
    ("pressure", 98, true),
    ("stability_off", 111, true),
    ("stability", 110, true),
    ("high", 17, true),
    ("fog", 115, true),
    ("parking", 116, true),
    ("left", 113, true),
    ("right", 37, true),
];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indicators {
    pub lamps: u16,
    /// P, R, N, D, S. 0 off, 1 white, 2 red.
    pub selector: [u8; 5],
}
impl Board {
    pub fn indicators(&self) -> Indicators {
        let p = &self.mcu;
        if p.in_standby() {
            return Indicators {
                lamps: 0,
                selector: [0; 5],
            };
        }
        let mut lamps = 0;
        for (i, (_, pin, polarity)) in LAMPS.iter().copied().enumerate() {
            let config = p
                .peek(0xc3f90040 + u32::from(pin) * 2, Width::Half)
                .unwrap_or(0);
            if config & 0xe00 == 0x200 && p.output_pin(pin) == polarity {
                lamps |= 1 << i;
            }
        }
        let selector = std::array::from_fn(|i| {
            if p.output_pin([1, 0, 79, 78, 77][i]) {
                2
            } else if p.output_pin([76, 75, 74, 73, 70][i]) {
                1
            } else {
                0
            }
        });
        Indicators { lamps, selector }
    }
}
