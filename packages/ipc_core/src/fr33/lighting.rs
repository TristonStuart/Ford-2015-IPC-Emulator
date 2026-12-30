//! Instrument lighting output. The two external devices see actual
//! I²C bytes. These observations never feed back into firmware state.
use super::Board;
use i2c_bus::pca995x::{Driver, Output};
use mpc5606s::REFERENCE_HZ;
const PORT: usize = 1;
pub const ADDRESSES: [u8; 2] = [0x60, 0x61];

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct FaceLight {
    /// Current-weighted mean per component on a 0…65535 scale.
    pub rgb: [u16; 3],
    pub white: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lighting {
    pub outputs: [[Output; 16]; 2],
    pub group: [u8; 2],
    pub faces: [FaceLight; 2],
}
impl Board {
    pub(crate) fn attach_lighting(&mut self) -> bool {
        // [ASSUMPTION LED-03] The register layout and command
        // sequence match the PCA9952/55 family. Part markings and
        // the transceiver wiring have not been inspected.
        let Some(bus) = self.mcu.i2c_bus(PORT) else {
            return false;
        };
        if ADDRESSES.iter().any(|&address| bus.occupied(address)) {
            return false;
        }
        ADDRESSES
            .into_iter()
            .all(|address| self.mcu.attach_i2c_device(PORT, address, Driver::default()))
    }
    pub fn lighting(&self) -> Option<Lighting> {
        let bus = self.mcu.i2c_bus(PORT)?;
        let drivers = [
            bus.device::<Driver>(ADDRESSES[0])?,
            bus.device::<Driver>(ADDRESSES[1])?,
        ];
        let outputs = drivers.map(|driver| {
            std::array::from_fn(|i| driver.output(i, self.now, REFERENCE_HZ).unwrap())
        });
        let group = drivers.map(Driver::group_duty);
        // [OBSERVER LED-04] Two triples per device tracked the OEM
        // gauge color menu. White drove eMIOS1 channels 20 and 22.
        // Left/right assignments, equal mixing and the supply rail are
        // provisional. Unassigned channels remain visible in outputs.
        let faces = std::array::from_fn(|side| {
            if self.mcu.in_standby() {
                return FaceLight::default();
            }
            let first = [8, 7][side];
            let rgb = std::array::from_fn(|i| {
                let a = u32::from(outputs[side][first + i].drive);
                let b = u32::from(outputs[side][13 + i].drive);
                ((a + b) / 2) as u16
            });
            let white = self
                .mcu
                .emios_channel(1, [20, 22][side], self.now)
                .filter(|s| s.source_hz != 0 && s.b != 0 && matches!(s.mode, 0x58 | 0x5a))
                .map_or(0, |s| {
                    let duty = u32::from(s.a.min(s.b)) * 65535 / u32::from(s.b);
                    if s.control & 0x80 != 0 {
                        65535 - duty as u16
                    } else {
                        duty as u16
                    }
                });
            FaceLight { rgb, white }
        });
        Some(Lighting {
            outputs,
            group,
            faces,
        })
    }
}
