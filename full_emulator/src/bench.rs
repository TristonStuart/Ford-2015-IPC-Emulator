use crate::Pacing;
use debugger::Trace;
use display::Framebuffer;
use ipc_core::{CYCLES_PER_MS, ClockPhase, Machine};
use vehicle::Vehicle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Budget,
    PopulatedFrame,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockObservation {
    pub phase: ClockPhase,
    pub system_hz: u32,
    pub completed: u64,
}
impl ClockObservation {
    pub fn sample(machine: &Machine) -> Self {
        let m = machine.board().peripherals();
        Self {
            phase: m.clock_phase(),
            system_hz: m.system_hz(),
            completed: m.mode_transitions(),
        }
    }
}
#[derive(Clone)]
pub struct Bench {
    pub observe_clock: Option<fn(u64, ClockObservation)>,
    previous_clock: Option<ClockObservation>,
    pub machine: Machine,
    pub vehicle: Option<Vehicle>,
    pub trace: Option<Trace>,
    pub display: Option<Framebuffer>,
    pub pacing: Pacing,
    /// Opt-in passive log. Streaming hosts drain it between execution slices.
    pub traffic: Option<Vec<ipc_core::Traffic>>,
    pub adapter: Option<Box<obdx_ft::Adapter>>,
    pub rate_rejections: u64,
    pub sent: u64,
    pub first_lcd: Option<u64>,
    next_sample: u64,
}
impl Bench {
    pub fn new(machine: Machine) -> Self {
        Self {
            machine,
            vehicle: None,
            observe_clock: None,
            previous_clock: None,
            trace: None,
            display: None,
            pacing: Pacing::Free,
            traffic: None,
            adapter: None,
            rate_rejections: 0,
            sent: 0,
            first_lcd: None,
            next_sample: 0,
        }
    }
    /// Run the supplied number of execution slots unless the caller
    /// requests a display capture or the CPU reports a model gap.
    pub fn run(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        self.advance(budget, stop_on_frame, None)
    }
    /// Signal durations are measured on the board timeline. A clock
    /// transition changes the number of instructions, never the pulse width.
    pub fn run_ms(&mut self, milliseconds: u32) -> Result<(), ipc_core::ExecutionError> {
        let end = self
            .machine
            .cycles()
            .saturating_add(u64::from(milliseconds) * CYCLES_PER_MS);
        self.advance(u64::MAX, false, Some(end)).map(|_| ())
    }
    fn flush_adapter(ft: &mut obdx_ft::Adapter, m: &mut Machine, misses: &mut u64) {
        for (channel, rate, frame) in ft.drain_frames() {
            // [MODEL FT-06] A mismatched sender cannot deliver a decoded
            // frame to this bit-rate domain. Count it for the host.
            if m.board().peripherals().can_stats(channel).wire_rate == rate {
                m.enqueue(channel, ipc_core::Node::Adapter, frame);
            } else {
                *misses += 1;
            }
        }
    }
    pub fn serial_input(&mut self, data: &[u8]) -> Result<(), String> {
        let ft = self.adapter.as_mut().ok_or("virtual adapter is closed")?;
        ft.feed(data, self.machine.cycles() / CYCLES_PER_MS);
        Self::flush_adapter(ft, &mut self.machine, &mut self.rate_rejections);
        Ok(())
    }
    fn sample_clock(&mut self) {
        if let Some(observe) = self.observe_clock {
            let sample = ClockObservation::sample(&self.machine);
            if self.previous_clock != Some(sample) {
                observe(self.machine.cycles(), sample);
                self.previous_clock = Some(sample);
            }
        }
    }
    fn advance(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
        until: Option<u64>,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        self.sample_clock();
        for _ in 0..budget {
            let m = &mut self.machine;
            if until.is_some_and(|end| m.cycles() >= end) {
                break;
            }
            if m.cycles() >= self.next_sample {
                let ms = m.cycles() / CYCLES_PER_MS;
                if let Some(v) = &mut self.vehicle {
                    v.advance(ms);
                    if ms % 40 == 28 {
                        m.drive_pin(0x7d, v.gear() != 0)
                    }
                    if let Some(f) = v.frame(ms) {
                        m.enqueue(ipc_core::Channel::Can1, ipc_core::Node::Vehicle, f);
                    }
                }
                if let Some(ft) = &mut self.adapter {
                    ft.advance(ms);
                    Self::flush_adapter(ft, m, &mut self.rate_rejections);
                }
                self.pacing.wait(m.cycles());
                self.next_sample = (ms + 1) * CYCLES_PER_MS;
            }
            if let Some(trace) = &mut self.trace {
                trace.observe(m.regs(), m.retired(), m.cycles())
            }
            let event = m.step()?;
            if self.observe_clock.is_some() {
                self.sample_clock();
            }
            if !event.traffic.is_empty()
                && let Some(ft) = &mut self.adapter
            {
                for &entry in &event.traffic {
                    ft.observe(entry, entry.transfer.end / CYCLES_PER_MS);
                }
                Self::flush_adapter(ft, &mut self.machine, &mut self.rate_rejections);
            }
            let m = &self.machine;
            if let Some(traffic) = &mut self.traffic
                && !event.traffic.is_empty()
            {
                traffic.extend(event.traffic);
            }
            for frame in event.transmitted {
                self.sent += 1;
                if let Some(car) = &mut self.vehicle {
                    car.observe(frame)
                }
            }
            if event.reset.is_some() {
                self.display = None
            } else if event.scan {
                self.display = display::render(m.board());
                if self.display.as_ref().is_some_and(Framebuffer::populated) {
                    self.first_lcd.get_or_insert(m.cycles());
                    if stop_on_frame {
                        self.pacing.wait(m.cycles());
                        return Ok(Progress::PopulatedFrame);
                    }
                }
            }
        }
        self.pacing.wait(self.machine.cycles());
        Ok(Progress::Budget)
    }
}
