//! Virtual PCM samples, in engineering units. These fields generate
//! CAN bytes only. Warning timing, gauges and text remain guest outputs.
use super::Vehicle;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum IdleStatus {
    #[default]
    Clear = 0,
    Countdown = 1,
    Stopped = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gauges {
    /// None retains the original linked-temperature bench experiment.
    pub cylinder_head_c: Option<i16>,
    pub engine_oil_c: Option<i16>,
    pub transmission_c: Option<i16>,
    /// Signed pressure relative to ambient, tenths of kPa.
    pub manifold_deci_kpa: i16,
    pub oil_pressure_low: bool,
    pub idle: IdleStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temperatures {
    pub coolant_c: i16,
    pub cylinder_head_c: i16,
    pub engine_oil_c: i16,
    pub transmission_c: i16,
}
pub(super) fn encode_celsius(degrees: i16) -> u32 {
    (i32::from(degrees) + 60).clamp(0, 255) as u32
}
impl Vehicle {
    pub fn temperatures(&self) -> Temperatures {
        // [ASSUMPTION VEH-06] The linked offsets are convenience
        // inputs from the first bench, not a thermal simulation.
        let coolant = self.coolant_c.clamp(-60, 195);
        let sample = |value: Option<i16>, offset| value.unwrap_or(coolant + offset).clamp(-60, 195);
        Temperatures {
            coolant_c: coolant,
            cylinder_head_c: sample(self.gauges.cylinder_head_c, 5),
            engine_oil_c: sample(self.gauges.engine_oil_c, 2),
            transmission_c: sample(self.gauges.transmission_c, -6),
        }
    }
}
impl Gauges {
    pub(super) fn pressure_field(self) -> u32 {
        // [ASSUMPTION VEH-07] 13-bit field in the low word of
        // 0x43E. Nominal zero is 2068. Preserve both signs and keep
        // the sample within its field even for direct API callers.
        (i32::from(self.manifold_deci_kpa) + 2068).clamp(0, 8191) as u32
    }
    pub(super) fn requests(self) -> u32 {
        // [ASSUMPTION VEH-08] Independent fields in the 0x421
        // status message. The idle notice never changes engine RPM.
        (self.idle as u32) << 16 | u32::from(self.oil_pressure_low) << 10
    }
}
