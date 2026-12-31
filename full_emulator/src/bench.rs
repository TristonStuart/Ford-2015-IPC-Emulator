use crate::Pacing;
use debugger::{Control, Position, Target, Trace};
use display::Framebuffer;
use ipc_core::{CYCLES_PER_MS, ClockPhase, Machine};
use vehicle::Vehicle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    WaitingForClock,
    Budget,
    PopulatedFrame,
    Standby,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockObservation {
    pub phase: ClockPhase,
    pub system_hz: u32,
    pub completed: u64,
    pub peripheral_masks: [u32; 4],
}
impl ClockObservation {
    pub fn sample(machine: &Machine) -> Self {
        let m = machine.board().peripherals();
        Self {
            phase: m.clock_phase(),
            system_hz: m.system_hz(),
            completed: m.mode_transitions(),
            peripheral_masks: m.peripheral_masks(),
        }
    }
}
#[derive(Clone)]
pub struct Bench {
    pub(crate) events: Option<Box<crate::events::Events>>,
    pub observe_clock: Option<fn(u64, ClockObservation)>,
    previous_clock: Option<ClockObservation>,
    pub machine: Machine,
    pub vehicle: Option<Vehicle>,
    /// Passive cabin controller view, retained by a bench checkpoint.
    pub mycolor: Option<vehicle::mycolor::MyColor>,
    /// Last observed BCM illumination on the simulated wire.
    pub panel_code: Option<u8>,
    pub trace: Option<Trace>,
    pub debug: Control,
    pub regions: Option<crate::regions::Profile>,
    boot: Option<crate::regions::BootWatch>,
    pub display: Option<Framebuffer>,
    pub pacing: Pacing,
    /// Opt-in passive log. Streaming hosts drain it between execution slices.
    pub traffic: Option<Vec<ipc_core::Traffic>>,
    pub adapter: Option<Box<obdx_ft::Adapter>>,
    pub rate_rejections: u64,
    pub excluded_ipc: usize,
    /// Controls only the external module CAN senders. Hardwired pins
    /// are independent. Set vehicle to None for a bare board.
    pub generated_can: bool,
    pub sent: u64,
    pub first_lcd: Option<u64>,
    next_sample: u64,
    timed_end: Option<(u64, u64)>,
}
impl Bench {
    pub fn new(machine: Machine) -> Self {
        Self {
            machine,
            events: None,
            vehicle: None,
            mycolor: None,
            panel_code: None,
            observe_clock: None,
            previous_clock: None,
            trace: None,
            debug: Control::default(),
            regions: None,
            boot: None,
            display: None,
            pacing: Pacing::Free,
            traffic: None,
            adapter: None,
            rate_rejections: 0,
            excluded_ipc: 0,
            generated_can: true,
            sent: 0,
            first_lcd: None,
            next_sample: 0,
            timed_end: None,
        }
    }
    /// Enable before running. Only the first retirement in application
    /// flash per reset needs individual instruction observation.
    pub fn observe_boot(&mut self) {
        self.boot = Some(Default::default());
    }

    pub fn boot_status(&self) -> Option<crate::regions::BootStatus> {
        self.boot.as_ref().map(|watch| watch.status(self))
    }

    /// Start a recording relative to this boundary. The embedding
    /// application chooses whether to attach its other vehicle nodes.
    pub fn play(&mut self, recording: &ipc_core::Recording) {
        self.excluded_ipc = recording.excluded_ipc;
        self.machine.set_recording(recording)
    }
    /// Run the supplied number of execution slots unless the caller
    /// requests a display capture or the CPU reports a model gap.
    pub fn run(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        if budget != 0 {
            self.timed_end = None
        }
        self.advance(budget, stop_on_frame, None)
    }
    /// Signal durations are measured on the board timeline. A clock
    /// transition changes the number of instructions, never the pulse width.
    pub fn run_ms(&mut self, milliseconds: u32) -> Result<Progress, ipc_core::ExecutionError> {
        self.run_for(milliseconds, false)
    }
    pub fn run_for(
        &mut self,
        milliseconds: u32,
        stop_on_frame: bool,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        if milliseconds == 0 {
            return Ok(Progress::Budget);
        }
        // An instruction may end just past a time boundary. Preserve
        // the requested deadline across slices so rounding does not
        // accumulate with the client's choice of update frequency.
        let now = self.machine.cycles();
        let previous = self
            .timed_end
            .take()
            .filter(|(actual, _)| *actual == now)
            .map_or(now, |(_, due)| due);
        let end = previous.saturating_add(u64::from(milliseconds) * CYCLES_PER_MS);
        let progress = self.advance(u64::MAX, stop_on_frame, Some(end))?;
        if progress == Progress::Budget {
            self.timed_end = Some((self.machine.cycles(), end))
        }
        Ok(progress)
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
    fn position(&self) -> Position {
        Position {
            pc: self.machine.regs().pc,
            tick: self.machine.cycles(),
            retired: self.machine.retired(),
        }
    }
    fn stopped(&mut self) -> Result<Progress, ipc_core::ExecutionError> {
        self.pacing.wait(self.machine.cycles());
        Ok(Progress::Stopped)
    }
    fn advance(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
        until: Option<u64>,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        let result = self.execute_until(budget, stop_on_frame, until);
        // A deadline can end immediately before the next sender tick.
        // Settle a ramp to the actual boundary without queuing a frame.
        // The next sample at the same ms contributes zero more travel.
        if let Some(v) = &mut self.vehicle
            && v.ramp().is_some()
        {
            v.advance(self.machine.cycles() / CYCLES_PER_MS);
        }
        self.sample_events();
        if let Err(ref failure) = result
            && let Some(log) = &mut self.events
        {
            log.fault(&self.machine, failure);
        }
        result
    }
    fn execute_until(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
        until: Option<u64>,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        self.sample_clock();
        if budget == 0 || until == Some(self.machine.cycles()) {
            return Ok(Progress::Budget);
        }
        self.debug.resume();
        // An entry breakpoint precedes the first fetch and host sampling.
        let pos = self.position();
        if !self.machine.in_standby() && self.debug.reached(Target::Pc(pos.pc), pos) {
            return self.stopped();
        }
        let mut remaining = budget;
        let observe_each = self.regions.is_some()
            || self.trace.is_some()
            || self.observe_clock.is_some()
            || self.debug.depth() != 0
            || matches!(self.debug.target(), Some(Target::Pc(_)));
        let mut watch_entry = self
            .boot
            .as_ref()
            .is_some_and(|w| !w.seen(self.machine.resets()));
        while remaining != 0 {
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
                    if self.generated_can
                        && let Some(f) = v.frame(ms)
                    {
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
            let event = if m.waiting_for_bus() {
                if until.is_none() && m.waiting_for_clock() {
                    self.pacing.wait(m.cycles());
                    return Ok(Progress::WaitingForClock);
                }
                let until = self.next_sample.min(until.unwrap_or(u64::MAX));
                let event = m.advance_bus_wait(until)?;
                if self.observe_clock.is_some() {
                    self.sample_clock()
                }
                event
            } else if m.in_standby() {
                // A slot budget cannot run down on a halted CPU. A
                // duration budget still services every host input and
                // device deadline. Do not trace phantom instructions.
                let end = until.map_or(m.cycles(), |end| end.min(self.next_sample));
                let event = m.advance_standby(end)?;
                if until.is_none() && event.is_none() {
                    self.pacing.wait(m.cycles());
                    return Ok(Progress::Standby);
                }
                if self.observe_clock.is_some() {
                    self.sample_clock()
                }
                event
            } else if observe_each || watch_entry {
                if let Some(trace) = &mut self.trace {
                    trace.observe(m.regs(), m.retired(), m.cycles())
                }
                self.debug.record(m.regs().pc, m.cycles(), m.retired());
                remaining -= 1;
                let pc = m.regs().pc;
                let tick = m.cycles();
                let retired = m.retired();
                let result = m.step_event();
                // [OBSERVER BOOT-01] The original instruction and event
                // are unchanged. Resume bounded execution after entry.
                if watch_entry && m.retired() != retired && crate::regions::index(pc) == 1 {
                    if let Some(watch) = self.boot.as_mut() {
                        watch.enter(m.resets());
                    }
                    watch_entry = false;
                }
                if let Some(log) = &mut self.regions {
                    log.observe(crate::regions::index(pc), pc, tick, m.retired() != retired)
                }
                let e = result?;
                if self.observe_clock.is_some() {
                    self.sample_clock()
                }
                if e.is_none() && matches!(self.debug.target(), Some(Target::Pc(_))) {
                    let position = self.position();
                    if self.debug.reached(Target::Pc(position.pc), position) {
                        return self.stopped();
                    }
                }
                e
            } else {
                let end = self.next_sample.min(until.unwrap_or(u64::MAX));
                let (attempts, e) = m.run_to_event(remaining, end)?;
                remaining -= attempts;
                e
            };
            let Some(event) = event else { continue };
            if event.reset.is_some()
                && let Some(watch) = self.boot.as_mut()
            {
                watch.clear();
                watch_entry = true;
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
            if event.reset.is_some() || event.standby {
                self.mycolor = None;
                self.panel_code = None;
            } else {
                for entry in &event.traffic {
                    if let Some(code) = vehicle::panel_code(entry) {
                        self.panel_code = Some(code);
                    }
                    if let Some(request) = vehicle::mycolor::MyColor::from_traffic(entry) {
                        self.mycolor = Some(request);
                    }
                }
            }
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
            let mut captured = false;
            // A host snapshot of the last scan loses its signal when
            // the controller powers down. Never add a synthetic scan.
            if event.reset.is_some() || event.standby || !m.board().peripherals().panel_active() {
                self.display = None
            } else if event.scan {
                self.display = display::render(m.board());
                if self.display.as_ref().is_some_and(Framebuffer::populated) {
                    self.first_lcd.get_or_insert(m.cycles());
                    captured = stop_on_frame;
                }
            }
            if let Some(log) = &mut self.events {
                log.sample(m, self.display.as_ref().map(|f| f.populated()))
            }
            // Deliver a completed slot's frame, interrupts and traffic
            // before reporting a stop at the following host boundary.
            if let Some(target) = self.debug.target() {
                let position = self.position();
                let actual = match target {
                    Target::Pc(_) => (!m.in_standby()).then_some(Target::Pc(position.pc)),
                    Target::Interrupt(_) => event.interrupt.map(|n| Target::Interrupt(Some(n))),
                    // Compare with the beginning of this slice. Arming
                    // again while already off waits for a new entry.
                    Target::BusOff(bus) => ipc_core::Channel::ALL
                        .get(bus as usize)
                        .and_then(|&channel| {
                            m.board()
                                .peripherals()
                                .can_stats(channel)
                                .history
                                .last_entry
                        })
                        .filter(|&tick| tick > pos.tick)
                        .map(|_| target),
                    Target::Reset => event.reset.map(|_| Target::Reset),
                    Target::Standby => event.standby.then_some(Target::Standby),
                    Target::Exception => event.exception.map(|_| Target::Exception),
                    Target::Scan => event.scan.then_some(Target::Scan),
                };
                if actual.is_some_and(|t| self.debug.reached(t, position)) {
                    return self.stopped();
                }
            }
            if captured {
                self.pacing.wait(m.cycles());
                return Ok(Progress::PopulatedFrame);
            }
        }
        if self.display.is_some() && !self.machine.board().peripherals().panel_active() {
            self.display = None;
        }
        self.pacing.wait(self.machine.cycles());
        Ok(Progress::Budget)
    }
}
