//! PXD10RM sections 25.4.2 and 32.4.5. PD0 can still see wake sources while
//! the CPU is stopped. Retain only the modeled PD0 registers at wake.
use super::*;

const WAKE: [u32; 9] = [0, 8, 0x14, 0x18, 0x1c, 0x28, 0x2c, 0x30, 0x34];
const DRUN: u32 = ME + 0x2c;
const DRUN_RETAINED: u32 = 0x000f_00a0;

pub(super) struct Retained {
    drun: u32,
    wake: [u32; 9],
    inputs: [u32; 34],
    counter: rtc::Counter,
    rtc: [u32; 3],
    sampler: can_sampler::Sampler,
    capture: [u32; 13],
    gates: [gates::Line; 2],
}
impl Retained {
    pub(super) fn capture(m: &Peripherals) -> Self {
        Self {
            drun: m.r.word(DRUN) & DRUN_RETAINED,
            wake: WAKE.map(|offset| m.r.word(wakeup::BASE + offset)),
            inputs: std::array::from_fn(|i| m.r.word(gpio::SIUL + 0x800 + 4 * i as u32)),
            counter: m.rtc.clone(),
            rtc: std::array::from_fn(|i| m.r.word(rtc::BASE + 4 * i as u32)),
            sampler: m.sampler.clone(),
            capture: std::array::from_fn(|i| m.r.word(can_sampler::BASE + 4 * i as u32)),
            gates: [m.gates[gates::RTC], m.gates[gates::SAMPLER]],
        }
    }
    pub(super) fn restore(self, m: &mut Peripherals, at: u64) {
        // [ASSUMPTION MODE-05] Restore the documented DRUN fields at
        // the default FIRC entry. No analog start latency or alternate
        // backup-RAM boot path. Wake latches remain guest-visible.
        let drun = (m.r.word(DRUN) & !DRUN_RETAINED) | self.drun;
        m.r.put(DRUN, drun);
        m.r.put(ME, 3 << 28 | drun);
        for (offset, value) in WAKE.into_iter().zip(self.wake) {
            m.r.put(wakeup::BASE + offset, value)
        }
        for (i, value) in self.inputs.into_iter().enumerate() {
            m.r.put(gpio::SIUL + 0x800 + 4 * i as u32, value)
        }
        m.rtc = self.counter;
        for (i, value) in self.rtc.into_iter().enumerate() {
            m.r.put(rtc::BASE + 4 * i as u32, value)
        }
        m.sampler = self.sampler;
        for (i, value) in self.capture.into_iter().enumerate() {
            m.r.put(can_sampler::BASE + 4 * i as u32, value)
        }
        m.gates.restore_backup(self.gates, at);
        rtc::sync(&mut m.r, &mut m.irq);
        wakeup::sync(&m.r, &mut m.irq);
        for port in &mut m.can {
            port.resample(&m.r, at)
        }
    }
}
