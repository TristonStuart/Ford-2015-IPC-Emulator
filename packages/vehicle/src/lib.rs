//! [ASSUMPTION VEH-01] Parked FR33 input profile based on the former
//! simulator's observations. Identifiers are fixed here independently
//! of the running firmware. No physical CAN back end.
mod abs;
mod bcm;
mod pcm;
mod rcm;
mod sccm;
use can::Frame;
pub use sccm::Button;

#[derive(Debug, Clone)]
pub struct Vehicle {
    pub ignition: bool,
    pub rpm: u16,
    pub speed_centi_kph: u16,
    pub coolant_c: i8,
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
            rpm: 0,
            speed_centi_kph: 0,
            coolant_c: 90,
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
        let phase = (millisecond % 40) as u8;
        self.pcm(phase)
            .or_else(|| self.bcm(phase))
            .or_else(|| self.brakes(phase))
            .or_else(|| self.steering(phase))
            .or_else(|| self.restraints(phase))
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
