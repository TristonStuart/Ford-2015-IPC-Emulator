//! Time-dependent external module state. The board never supplies trip,
//! telltale, motor or UI values to this model.
use super::Vehicle;

#[derive(Clone, Debug, Default)]
pub struct Network {
    pub(crate) last_ms: Option<u64>,
    pub(super) ramp: Option<crate::Ramp>,
    key_since: Option<u64>,
    quiet_since: Option<u64>,
    body: [bool; 6],
    illumination: u8,
    ran: bool,
    stalk_since: u64,
    stalk: u8,
    pub(crate) low: [bool; 4],
    pub(crate) distance: u64,
    pub(crate) fuel: u64,
}
impl Vehicle {
    pub fn gear(&self) -> u8 {
        self.selector
            .unwrap_or(if self.ignition && self.speed_centi_kph != 0 {
                3
            } else {
                0
            })
    }
    /// This policy belongs to the external senders. A quiet car never
    /// silences injected traffic, playback, the IPC or the serial adapter.
    pub fn bus_quiet(&self, ms: u64) -> bool {
        !self.ignition
            && self
                .quiet_after_ms
                .zip(self.network.quiet_since)
                .is_some_and(|(length, start)| ms.saturating_sub(start) >= u64::from(length))
    }
    /// Advance exactly once for a host timestamp. Positions are integrated
    /// independently of the receiving cluster and wrap on the wire.
    pub fn advance(&mut self, ms: u64) {
        let travel = self.sample_ramp(ms);
        let illumination = self.dimmer_request();
        let n = &mut self.network;
        let dt = ms.saturating_sub(n.last_ms.unwrap_or(ms));
        n.last_ms = Some(ms);
        // [ASSUMPTION VEH-04] All senders share a configurable off delay.
        // Door, hood and light changes start another interval. Hazards
        // sustain activity. No IPC output or guest timer controls this.
        let body = [
            self.driver,
            self.passenger,
            self.hood,
            self.parking,
            self.fog,
            self.high_beam,
        ];
        if self.ignition || (self.bcm_online && self.turn == 3) {
            n.quiet_since = None;
        } else if body != n.body || n.illumination != illumination || n.quiet_since.is_none() {
            n.quiet_since = Some(ms);
        }
        n.body = body;
        n.illumination = illumination;
        if self.ignition {
            n.key_since.get_or_insert(ms);
            n.ran |= self.rpm != 0;
            // [ASSUMPTION VEH-02] Provisional wheel and fuel counter units
            // from the development vehicle profile. No idle burn model.
            if self.pcm_online {
                let delta =
                    travel.unwrap_or_else(|| u128::from(self.speed_centi_kph) * u128::from(dt));
                n.distance = ((u128::from(n.distance) + delta) % (72_000 * 256)) as u64;
                if self.rpm > 0 {
                    n.fuel = ((u128::from(n.fuel) + delta * u128::from(self.consumption_tenths))
                        % (9_000_000 * 1024)) as u64;
                }
            }
        } else {
            n.key_since = None;
            n.ran = false;
        }
        let turn = if self.ignition || self.turn == 3 {
            self.turn & 3
        } else {
            0
        };
        if turn != n.stalk {
            n.stalk_since = ms;
            n.stalk = turn;
        }
        // [ASSUMPTION VEH-03] Example BCM pressure hysteresis, in kPa.
        for (low, kpa) in n.low.iter_mut().zip(self.pressure_kpa) {
            *low = kpa < if *low { 180 } else { 165 };
        }
    }
    pub(super) fn mil_request(&self, ms: u64) -> u32 {
        let n = &self.network;
        let elapsed = ms.saturating_sub(n.key_since.unwrap_or(ms));
        // [ASSUMPTION VEH-03] Estimated PCM readiness timing. The guest
        // chooses how to drive the actual lamp in response to this request.
        if !self.ignition {
            0
        } else if self.mil_fault {
            1
        } else if self.rpm != 0 {
            0
        } else if self.incomplete && !n.ran && (17900..25580).contains(&elapsed) {
            2
        } else {
            1
        }
    }
    pub(super) fn indicator(&self, ms: u64) -> u32 {
        if ms.saturating_sub(self.network.stalk_since) % 720 < 360 {
            self.network.stalk.into()
        } else {
            0
        }
    }
}
