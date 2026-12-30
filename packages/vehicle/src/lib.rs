//! [ASSUMPTION VEH-01] Parked FR33 input profile based on the former
//! simulator's observations. Identifiers are fixed here independently
//! of the running firmware. No physical CAN back end.
mod abs;
pub use abs::AbsInputs;
mod bcm;
pub use bcm::{PanelMode, PanelSettings, panel_code};
mod drive;
pub use drive::{Ramp, RampTarget};
mod gauges;
pub use gauges::{Gauges, IdleStatus, Temperatures};
pub mod mycolor;
mod network;
mod pcm;
pub use network::Network;
mod rcm;
mod sccm;
use can::Frame;
pub use sccm::Button;

/// [ASSUMPTION VEH-04] Unmeasured post-ignition activity of the other
/// modules. Does not put the cluster to sleep or gate a physical wire.
pub const DEFAULT_QUIET_MS: u32 = 10_000;

#[derive(Debug, Clone)]
pub struct Vehicle {
    pub ignition: bool,
    /// None keeps the simulated modules transmitting through key-off.
    pub quiet_after_ms: Option<u32>,
    pub rpm: u16,
    pub speed_centi_kph: u16,
    pub abs: AbsInputs,
    pub network: Network,
    pub selector: Option<u8>,
    pub turn: u8,
    pub gauges: Gauges,
    pub coolant_c: i16,
    pub intake_c: i16,
    pub afr_tenths: u16,
    pub consumption_tenths: u16,
    pub pressure_kpa: [u16; 4],
    pub lateral_centi_g: i16,
    pub longitudinal_centi_g: i16,
    pub parking: bool,
    pub panel: PanelSettings,
    /// Explicit CAN byte, used only in raw mode.
    pub dimmer: u8,
    pub hold_dimmer: bool,
    pub high_beam: bool,
    pub fog: bool,
    pub driver: bool,
    pub passenger: bool,
    pub park_brake: bool,
    pub airbag_fault: bool,
    pub abs_fault: bool,
    pub slip: bool,
    pub stability_off: bool,
    pub mil_fault: bool,
    pub pedal: bool,
    pub incomplete: bool,
    pub abs_online: bool,
    pub sccm_online: bool,
    pub rcm_online: bool,
    pub charging: bool,
    pub hood: bool,
    pub brake_warning: bool,
    pub belt: bool,
    pub button: Option<Button>,
    pub park_aid: bool,
    pub pcm_online: bool,
    pub bcm_online: bool,
}
impl Default for Vehicle {
    fn default() -> Self {
        Self {
            ignition: true,
            quiet_after_ms: Some(DEFAULT_QUIET_MS),
            rpm: 0,
            speed_centi_kph: 0,
            abs: AbsInputs::default(),
            network: Default::default(),
            selector: None,
            turn: 0,
            gauges: Default::default(),
            coolant_c: 90,
            intake_c: 25,
            afr_tenths: 147,
            consumption_tenths: 100,
            pressure_kpa: [220, 225, 235, 230],
            lateral_centi_g: 0,
            longitudinal_centi_g: 0,
            parking: false,
            panel: PanelSettings::default(),
            dimmer: 0,
            hold_dimmer: false,
            high_beam: false,
            fog: false,
            driver: false,
            passenger: false,
            park_brake: false,
            airbag_fault: false,
            abs_fault: false,
            slip: false,
            stability_off: false,
            mil_fault: false,
            pedal: false,
            incomplete: false,
            abs_online: true,
            sccm_online: true,
            rcm_online: true,
            charging: true,
            hood: false,
            brake_warning: false,
            belt: false,
            button: None,
            park_aid: false,
            pcm_online: true,
            bcm_online: true,
        }
    }
}
fn sample(id: u16, n: usize, a: u32, b: u32) -> Frame {
    let bytes = ((u64::from(a) << 32) | u64::from(b)).to_be_bytes();
    Frame::new(id, &bytes[..n]).expect("vehicle profile frame")
}
impl Vehicle {
    /// The host calls this once per virtual millisecond. Missing samples
    /// leave the bus idle. The controller decides which identifiers it accepts.
    pub fn frame(&self, millisecond: u64) -> Option<Frame> {
        if self.bus_quiet(millisecond) {
            return None;
        }
        let phase = (millisecond % 40) as u8;
        self.pcm(phase, millisecond)
            .or_else(|| self.bcm(phase, millisecond))
            .or_else(|| self.brakes(phase).filter(|_| self.abs_online))
            .or_else(|| self.steering(phase).filter(|_| self.sccm_online))
            .or_else(|| self.restraints(phase).filter(|_| self.rcm_online))
    }
    pub fn observe(&mut self, f: Frame) {
        if !f.is_extended()
            && !f.is_remote()
            && self.bcm_online
            && f.id() == 0x30a
            && let Some(byte) = f.data().first()
        {
            match byte >> 2 & 3 {
                0 => self.park_aid = false,
                1 => self.park_aid = true,
                _ => {}
            }
        }
    }
}
