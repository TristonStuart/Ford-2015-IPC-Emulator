//! Mode entry controller. The oscillator, PLL and clock switch are separate
//! events. Polls do not cause progress. See PXD10RM sections 25.3–25.4.
use crate::clocks::{self, ClockConfig, Domain, PLL0, PLL1, REFERENCE_HZ};
use crate::registers::{ME, Registers};
use e200::Width;

const CONTROL: u32 = ME + 4;
const ENABLE: u32 = ME + 8;
const STATUS: u32 = ME + 12;
const INVALID: u32 = ME + 0x14;
const TRANSITION: u32 = 1 << 27;
const RUN0: u32 = ME + 0x30;
const OSC: u32 = 0x20;
const PLL: u32 = 0x40;
const AUX_PLL: u32 = 0x80;
const MODES: u32 = 0x25ff;
const MANDATORY: u32 = 0x1d;
const STANDBY: u32 = 13;
pub(super) const PCTL: &[u32] = &[
    4, 5, 10, 16, 17, 23, 32, 44, 45, 46, 47, 48, 49, 56, 60, 61, 62, 63, 68, 69, 72, 73, 91, 92,
    104,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockPhase {
    Stable,
    Crystal,
    Lock,
    Switch,
    DivideBy8,
    DivideBy4,
    DivideBy2,
    WaitingForSource,
    Suspending,
    Standby,
}

#[derive(Clone)]
struct Request {
    mode: u32,
    config: u32,
    gates: [u32; 4],
    phase: ClockPhase,
    due: u64,
}

#[derive(Clone)]
pub(crate) struct ModeEntry {
    pub domain: Domain,
    pub profile: ClockConfig,
    first: Option<u32>,
    pending: Option<Request>,
    pub transitions: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Write {
    Accepted,
    Reset,
    Unsupported,
}

pub(crate) fn initialize(r: &mut Registers) {
    // CPU execution starts in DRUN after the boot ROM reset phases.
    r.put(ME, 0x301f0010);
    r.put(CONTROL, 0x3000a50f);
    r.put(ENABLE, 0x1f);
    for off in [0x24, 0x2c, 0x30, 0x34, 0x38, 0x3c] {
        r.put(ME + off, 0x001f0010)
    }
    r.put(ME + 0x28, 0x009f0010);
    r.put(ME + 0x40, 0x001a0010);
    r.put(ME + 0x48, 0x00150010);
    r.put(ME + 0x54, 0x0085001f);
    clocks::initialize(r);
}

fn flags(r: &mut Registers, invalid: u32) {
    r.put(INVALID, r.word(INVALID) | invalid);
    r.put(STATUS, r.word(STATUS) | 4);
}
fn pctl(a: u32) -> bool {
    a >= ME + 0xc0 && PCTL.contains(&(a - (ME + 0xc0)))
}

fn readback(r: &Registers, mode: u32) -> [u32; 4] {
    // [MODEL MODE-02] Run states latch at mode entry. The autonomous
    // system timer, wake logic and watchdog have separate clock paths.
    let mut gates = [0; 4];
    for &index in PCTL {
        let selector = r.read(ME + 0xc0 + index, Width::Byte);
        let policy = if mode == STANDBY {
            // [MODEL MODE-04] Only reference-clocked, powered blocks
            // can continue to work after the system clock disappears.
            let config = r.word(ME + 0x54);
            match index as usize {
                crate::gates::RTC if crate::rtc::clock_available(r, config) => {}
                crate::gates::SAMPLER => {}
                _ => continue,
            }
            ME + 0xa0 + ((selector >> 3) & 7) * 4
        } else {
            ME + 0x80 + (selector & 7) * 4
        };
        if r.word(policy) & (1 << mode) != 0 {
            gates[index as usize / 32] |= 1 << (index % 32);
        }
    }
    gates
}
pub(super) fn initialize_drun(r: &mut Registers, run_pc0: u8) {
    r.put(ME + 0x80, u32::from(run_pc0));
    for (i, mask) in readback(r, 3).into_iter().enumerate() {
        r.put(ME + 0x60 + i as u32 * 4, mask)
    }
}
pub(crate) fn readable(a: u32, w: Width) -> bool {
    let offset = (a & !3) - ME;
    matches!(
        offset,
        0 | 4 | 8 | 12 | 16 | 20 | 0x24..=0x40 | 0x48 | 0x54 | 0x60..=0x6c | 0x80..=0xbc
    ) || (0..w as u32).all(|i| pctl(a + i))
}

impl ModeEntry {
    pub fn new(profile: ClockConfig, now: u64) -> Self {
        Self {
            domain: Domain::new(now),
            profile,
            first: None,
            pending: None,
            transitions: 0,
        }
    }
    pub fn phase(&self) -> ClockPhase {
        if self.domain.hz() == 0 {
            return ClockPhase::Standby;
        }
        self.pending
            .as_ref()
            .map_or(ClockPhase::Stable, |p| p.phase)
    }
    pub fn deadline(&self) -> u64 {
        self.pending.as_ref().map_or(u64::MAX, |p| p.due)
    }
    pub fn write(&mut self, r: &mut Registers, a: u32, w: Width, v: u32, now: u64) -> Write {
        if !readable(a, w) {
            return Write::Unsupported;
        }
        let offset = (a & !3) - ME;
        let shift = 8 * (4 - w as u32 - (a & 3));
        let lanes = w.mask() << shift;
        let data = (v & w.mask()) << shift;
        let p = a & !3;
        let old = r.word(p);
        let next = (old & !lanes) | data;
        let value = match offset {
            4 if w == Width::Word => return self.command(r, next, now),
            8 => (next & MODES) | MANDATORY,
            12 | 20 => old & !data,
            16 => next & 15,
            0x24..=0x40 | 0x48 | 0x54 if w == Width::Word => next & 0x009f00ff,
            0x80..=0x9c => next & 0xff,
            0xa0..=0xbc => next & 0x2500,
            0xc0..=0x14c => next & 0x7f7f7f7f,
            _ => return Write::Unsupported,
        };
        r.put(p, value);
        Write::Accepted
    }
    fn command(&mut self, r: &mut Registers, value: u32, now: u64) -> Write {
        let target = value >> 28;
        let last = self.first.take();
        // Section 25.4.5.2 checks absent and disabled modes even
        // on the first write or an incomplete command.
        if MODES & (1 << target) == 0 {
            flags(r, 2);
            return Write::Accepted;
        }
        if r.word(ENABLE) & (1 << target) == 0 {
            flags(r, 4);
            return Write::Accepted;
        }
        match value & 65535 {
            0x5af0 => {
                self.first = Some(target);
                r.put(CONTROL, target << 28 | 0xa50f);
                return Write::Accepted;
            }
            0xa50f if last == Some(target) => {}
            _ => return Write::Accepted,
        }
        if target == 0 {
            return Write::Reset;
        }
        if self.pending.is_some() {
            flags(r, 16);
            return Write::Accepted;
        }
        if target == STANDBY {
            // PXD10RM section 25.4.2. A pending wake prevents the transition.
            // Check again at the clock stop boundary for a late edge.
            if !crate::wakeup::request(r) {
                self.pending = Some(Request {
                    mode: target,
                    config: r.word(ME + 0x54),
                    gates: readback(r, target),
                    phase: ClockPhase::Suspending,
                    due: now.saturating_add(1),
                });
                r.put(ME, r.word(ME) | TRANSITION);
            }
            return Write::Accepted;
        }
        // [UNIMPLEMENTED MODE-01] HALT, STOP, SAFE and TEST have no
        // timing models. Never simulate completion for a missing mode.
        if !(3..=7).contains(&target) {
            return Write::Unsupported;
        }
        let config = r.word(RUN0 + target * 4 - 16);
        let sources = config & 0xf0;
        let needed = match config & 15 {
            0 | 1 => 0x10,
            3 => OSC,
            4 => OSC | PLL,
            _ => 0,
        };
        if needed == 0
            || sources & needed != needed
            || sources & (PLL | AUX_PLL) != 0 && sources & OSC == 0
        {
            r.put(STATUS, r.word(STATUS) | 8);
            return Write::Accepted;
        }
        let mut request = Request {
            mode: target,
            config,
            gates: readback(r, target),
            phase: ClockPhase::Switch,
            due: now + 1,
        };
        let running = r.word(ME);
        r.put(ME, running | TRANSITION);
        if sources & OSC != 0 && running & OSC == 0 {
            let delay = self.profile.startup_ticks(r);
            request.phase = if delay == u64::MAX {
                ClockPhase::WaitingForSource
            } else {
                ClockPhase::Crystal
            };
            request.due = now.saturating_add(delay);
        } else {
            self.wait_for_plls(r, &mut request, now)
        }
        self.pending = Some(request);
        Write::Accepted
    }
    fn wait_for_plls(&self, r: &Registers, p: &mut Request, now: u64) {
        let enable = p.config & !r.word(ME) & (PLL | AUX_PLL);
        if enable == 0 {
            p.phase = ClockPhase::Switch;
            p.due = now + 1;
            return;
        }
        for (bit, addr) in [(PLL, PLL0), (AUX_PLL, PLL1)] {
            if enable & bit != 0 && self.profile.pll_hz(r, addr).is_none() {
                p.phase = ClockPhase::WaitingForSource;
                p.due = u64::MAX;
                return;
            }
        }
        p.phase = ClockPhase::Lock;
        p.due = now + u64::from(self.profile.lock_us) * (REFERENCE_HZ / 1_000_000);
    }
    pub fn advance(&mut self, r: &mut Registers, time: u64) {
        while self.deadline() <= time && self.deadline() != u64::MAX {
            let mut p = self.pending.take().unwrap();
            let at = p.due;
            match p.phase {
                ClockPhase::Suspending => {
                    if crate::wakeup::request(r) {
                        r.put(ME, r.word(ME) & !TRANSITION);
                        break;
                    }
                    // [MODEL MODE-04] The MCTL slot completes. The
                    // power sequencer stops the core and main clocks.
                    // I_MTC is not asserted on low-power entry.
                    self.domain.select(0, at);
                    r.put(ME, STANDBY << 28 | p.config);
                    for (i, mask) in p.gates.into_iter().enumerate() {
                        r.put(ME + 0x60 + 4 * i as u32, mask);
                    }
                    self.transitions += 1;
                    break;
                }
                ClockPhase::Crystal => {
                    clocks::ready(r);
                    r.put(ME, r.word(ME) | OSC);
                    self.wait_for_plls(r, &mut p, at);
                }
                ClockPhase::Lock => {
                    for (bit, addr) in [(PLL, PLL0), (AUX_PLL, PLL1)] {
                        if p.config & bit != 0 {
                            clocks::lock(r, addr, true)
                        }
                    }
                    r.put(ME, r.word(ME) | (p.config & (PLL | AUX_PLL)));
                    p.phase = ClockPhase::Switch;
                    p.due = at + 1;
                }
                ClockPhase::Switch
                | ClockPhase::DivideBy8
                | ClockPhase::DivideBy4
                | ClockPhase::DivideBy2 => {
                    let source = p.config & 15;
                    if let Some(hz) = self.profile.source_hz(r, source) {
                        // [MODEL CLOCK-04] PXD10RM Table 8-30. Count raw PLL
                        // output periods only on a new primary PLL selection.
                        if source == 4 && r.word(ME) & 15 != 4 && r.word(PLL0) & 0x100 != 0 {
                            use ClockPhase::*;
                            let stage = match p.phase {
                                Switch => Some((DivideBy8, 8, 8)),
                                DivideBy8 => Some((DivideBy4, 4, 16)),
                                DivideBy4 => Some((DivideBy2, 2, 32)),
                                _ => None,
                            };
                            if let Some((phase, div, periods)) = stage {
                                self.domain.select((hz / div).max(1), at);
                                p.phase = phase;
                                p.due = at + (periods * REFERENCE_HZ).div_ceil(u64::from(hz));
                                self.pending = Some(p);
                                continue;
                            }
                        }
                        self.domain.select(hz, at);
                        clocks::lock(r, PLL0, p.config & PLL != 0);
                        clocks::lock(r, PLL1, p.config & AUX_PLL != 0);
                        r.put(clocks::SELECT_STATUS, source << 24);
                        r.put(ME, p.mode << 28 | p.config);
                        for (i, mask) in p.gates.into_iter().enumerate() {
                            r.put(ME + 0x60 + 4 * i as u32, mask)
                        }
                        r.put(STATUS, r.word(STATUS) | 1);
                        self.transitions += 1;
                        break;
                    }
                    p.phase = ClockPhase::WaitingForSource;
                    p.due = u64::MAX;
                }
                ClockPhase::WaitingForSource | ClockPhase::Stable | ClockPhase::Standby => break,
            }
            self.pending = Some(p)
        }
    }
}
