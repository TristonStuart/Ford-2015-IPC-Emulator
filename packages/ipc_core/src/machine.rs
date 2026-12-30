use crate::fr33::Board;
use can::Frame;
use e200::{Processor, Registers, StepError};
use images::{Boot, ImageError, ImageSet};
use mpc5606s::{Coverage, ResetCause};

#[derive(Clone, Copy, Debug)]
pub struct Checkstop {
    pub pc: u32,
    pub msr: u32,
    pub tick: u64,
    pub fault: e200::BusFault,
}
#[derive(Default, Debug)]
pub struct Event {
    /// A completed slot actually stopped the processor clock.
    pub standby: bool,
    /// The instruction has issued a read that the board cannot yet finish.
    pub held_read: bool,
    pub scan: bool,
    pub exception: Option<crate::ExceptionEntry>,
    pub reset: Option<ResetCause>,
    pub interrupt: Option<u16>,
    pub transmitted: Vec<Frame>,
    pub traffic: Vec<can::Traffic>,
}
#[derive(Clone)]
pub struct Machine {
    board: Board,
    processor: Processor,
    cache: e200::DecodeCache,
    estimate: Option<Box<crate::timing::Estimate>>,
    boot: Boot,
    retired: u64,
    resets: u64,
    standby_entries: u64,
    last_standby: Option<u64>,
    last_wake: Option<(u64, u32)>,
    read_wait: Option<e200::BusFault>,
    wait_ticks: u64,
    checkstops: u64,
    last_checkstop: Option<Checkstop>,
    last_reset: Option<(u64, ResetCause)>,
    exceptions: u64,
    last_exception: Option<crate::ExceptionEntry>,
    interrupts: u64,
    scans: u64,
    received: u64,
}
impl Machine {
    pub fn new(images: &ImageSet, boot: Boot, coverage: Coverage) -> Result<Self, ImageError> {
        Self::with_clocks(images, boot, coverage, crate::ClockConfig::default())
    }
    pub fn with_clocks(
        images: &ImageSet,
        boot: Boot,
        coverage: Coverage,
        profile: crate::ClockConfig,
    ) -> Result<Self, ImageError> {
        let entry = images.entry(boot)?;
        Ok(Self {
            board: Board::new(images, coverage, profile),
            processor: Processor::new(entry),
            cache: Default::default(),
            estimate: None,
            boot,
            retired: 0,
            resets: 0,
            standby_entries: 0,
            last_standby: None,
            last_wake: None,
            read_wait: None,
            wait_ticks: 0,
            checkstops: 0,
            last_checkstop: None,
            last_reset: None,
            exceptions: 0,
            last_exception: None,
            interrupts: 0,
            scans: 0,
            received: 0,
        })
    }
    pub fn board(&self) -> &Board {
        &self.board
    }
    pub fn identity(&self) -> crate::Identity {
        self.processor.identity
    }
    pub fn set_identity(&mut self, id: crate::Identity) {
        self.processor.identity = id
    }
    pub fn clear_reservation(&mut self) {
        self.processor.clear_reservation()
    }
    pub fn regs(&self) -> &Registers {
        &self.processor.regs
    }
    /// Counts fixed reference ticks for external devices and host timestamps.
    pub fn cycles(&self) -> u64 {
        self.board.cycles()
    }
    pub fn retired(&self) -> u64 {
        self.retired
    }
    pub fn checkstops(&self) -> u64 {
        self.checkstops
    }
    pub fn last_checkstop(&self) -> Option<Checkstop> {
        self.last_checkstop
    }
    pub fn checkstop(&self) -> Option<e200::BusFault> {
        self.processor.checkstop()
    }
    pub fn exceptions(&self) -> u64 {
        self.exceptions
    }
    pub fn last_exception(&self) -> Option<crate::ExceptionEntry> {
        self.last_exception
    }
    pub fn resets(&self) -> u64 {
        self.resets
    }
    pub fn in_standby(&self) -> bool {
        self.board.mcu.in_standby()
    }
    pub fn waiting_for_bus(&self) -> bool {
        self.read_wait.is_some()
    }
    /// [OBSERVER HOST-04] Slot-only runs yield on an unclocked
    /// graphics wait. A duration budget can still advance other
    /// devices, including the watchdog and virtual wires.
    pub fn waiting_for_clock(&self) -> bool {
        self.read_wait
            .is_some_and(|f| (0x8000_0000..=0x80ff_ffff).contains(&f.address))
            && self.board.mcu.graphics_clock_stopped()
    }
    pub fn bus_wait_ticks(&self) -> u64 {
        self.wait_ticks
    }
    pub fn standby_entries(&self) -> u64 {
        self.standby_entries
    }
    pub fn last_standby(&self) -> Option<u64> {
        self.last_standby
    }
    /// Reference tick and WKPU WISR sampled before the wake-up reset.
    pub fn last_wake(&self) -> Option<(u64, u32)> {
        self.last_wake
    }
    pub fn scans(&self) -> u64 {
        self.scans
    }
    pub fn interrupts(&self) -> u64 {
        self.interrupts
    }
    pub fn received(&self) -> u64 {
        self.received
    }
    /// Set an analog level prior to sampling. On the FR33 board, a change
    /// to the external selector pin updates channel 37 again.
    pub fn drive_analog(&mut self, channel: u8, level: u16) -> bool {
        self.board.set_analog_input(channel, level)
    }
    /// Attach a byte-register fixture for an explicit bus experiment.
    pub fn attach_i2c(&mut self, port: usize, address: u8, data: [u8; 256]) -> bool {
        self.board.mcu.attach_i2c(port, address, data)
    }
    pub fn attach_i2c_device<D: i2c_bus::Device + Clone>(
        &mut self,
        port: usize,
        address: u8,
        device: D,
    ) -> bool {
        self.board.mcu.attach_i2c_device(port, address, device)
    }
    /// The lighting pair is selected by the experiment, never by a
    /// firmware identifier, instruction or first access.
    pub fn attach_lighting(&mut self) -> bool {
        self.board.attach_lighting()
    }
    pub fn drive_pin(&mut self, pin: u8, high: bool) {
        self.board.set_input_pin(pin, high)
    }
    pub fn enqueue(&mut self, bus: can::Channel, source: can::Node, f: Frame) {
        self.board.mcu.enqueue(bus, source, f, self.board.now);
        self.board.schedule();
    }
    /// Switch host-side instruction memoization without changing guest
    /// state or bus visibility. Every attempt still fetches its operands.
    pub fn set_decode_cache(&mut self, enabled: bool) {
        self.cache.set_enabled(enabled)
    }
    /// Change a timing experiment. Existing board time is preserved.
    /// Estimated counters start anew when the selected policy changes.
    pub fn set_timing(&mut self, policy: crate::Timing) {
        if self.timing() != policy {
            self.board.timed_graphics = policy == crate::Timing::Board;
            self.estimate = (policy != crate::Timing::Fixed)
                .then(|| Box::new(crate::timing::Estimate::new(policy)));
        }
    }
    pub fn timing(&self) -> crate::Timing {
        self.estimate
            .as_ref()
            .map_or(crate::Timing::Fixed, |p| p.policy)
    }
    pub fn cycle_counts(&self) -> Option<crate::CycleCounts> {
        self.estimate.as_ref().map(|s| s.counts)
    }
    pub fn set_eeprom_cycle_us(&mut self, us: u32) {
        self.board.chip.set_cycle_us(us)
    }
    pub fn trace_eeprom(&mut self, on: bool) {
        self.board.chip.set_tracing(on)
    }
    pub fn drain_eeprom(&mut self) -> impl Iterator<Item = crate::fr33::eeprom::Transaction> + '_ {
        self.board.chip.drain_transactions()
    }
    /// Schedule a pair of external CAN tracks relative to this boundary.
    pub fn set_recording(&mut self, recording: &can::Recording) {
        for bus in can::Channel::ALL {
            self.board
                .mcu
                .set_playback(bus, recording.playback(bus, self.board.now));
        }
        self.board.schedule();
    }
    pub fn set_peer_ack(&mut self, bus: can::Channel, present: bool) {
        self.board.mcu.set_peer_ack(bus, present)
    }
    pub fn set_tx_fault(&mut self, bus: can::Channel, enabled: bool) {
        self.board.mcu.set_tx_fault(bus, enabled)
    }
    pub fn set_wire_rate(&mut self, bus: can::Channel, hz: u32) -> bool {
        self.board.mcu.set_wire_rate(bus, hz)
    }
    pub fn receive(&mut self, f: Frame) -> bool {
        let accepted = self.board.mcu.receive(f, self.board.now);
        self.board.schedule();
        self.received += u64::from(accepted);
        accepted
    }
    pub fn last_reset(&self) -> Option<(u64, ResetCause)> {
        self.last_reset
    }
    pub fn functional_reset(&mut self) {
        self.reset(ResetCause::Host)
    }
    fn reset(&mut self, cause: ResetCause) {
        self.read_wait = None;
        if cause == ResetCause::StandbyWake {
            self.last_wake = Some((self.cycles(), self.board.mcu.wake_flags()));
        }
        self.last_reset = Some((self.cycles(), cause));
        self.resets += 1;
        self.board.reset(cause);
        if let Some(timing) = &mut self.estimate {
            timing.reset()
        }
        // [MODEL FLASH-01] Read the committed vector on every restart.
        // Do not reuse a cached entry if firmware changed that word.
        let offset = self.boot.entry_offset();
        let entry = u32::from_be_bytes(
            self.board.mcu.code_flash()[offset..offset + 4]
                .try_into()
                .unwrap(),
        );
        // [ASSUMPTION RESET-04] The three functional paths assert
        // core reset with power maintained. A destructive reset or
        // standby exit reconstructs the powered-down core. No boot
        // ROM register initialization sequence has been supplied.
        match cause {
            ResetCause::Software | ResetCause::Checkstop | ResetCause::Host => {
                self.processor.functional_reset(entry)
            }
            ResetCause::WatchdogAccess | ResetCause::WatchdogExpired | ResetCause::StandbyWake => {
                let id = self.processor.identity;
                self.processor = Processor::new(entry);
                self.processor.identity = id
            }
        }
    }
    /// Advance a halted board to its next device event or a finite
    /// reference-time deadline. This cannot consume a processor slot.
    /// A wake request asserted by a pin can complete at the current tick.
    pub fn advance_standby(&mut self, deadline: u64) -> Result<Option<Event>, StepError> {
        if !self.in_standby() {
            return Ok(None);
        }
        self.idle_until(deadline)
    }
    /// [MODEL DFLASH-06] A pending load or fetch holds the instruction at
    /// its original PC. After the controller releases the bus the CPU
    /// resumes its unaccepted beat without a mid-load interrupt.
    pub fn advance_bus_wait(&mut self, deadline: u64) -> Result<Option<Event>, StepError> {
        let Some(held) = self.read_wait else {
            return Ok(None);
        };
        if deadline == u64::MAX && self.waiting_for_clock() {
            return Ok(None);
        }
        let start = self.cycles();
        let result = self.idle_until(deadline);
        self.wait_ticks += self.cycles() - start;
        if !self
            .board
            .mcu
            .transfer_pending(mpc5606s::GraphicsMaster::Cpu, held.address)
        {
            self.read_wait = None;
        }
        result
    }
    fn idle_until(&mut self, deadline: u64) -> Result<Option<Event>, StepError> {
        let Some(tick) = self.board.idle_until(deadline)? else {
            return Ok(None);
        };
        let reset = self.board.mcu.reset_requested;
        let mut event = Event {
            reset,
            ..Event::default()
        };
        self.collect(&mut event, tick);
        if let Some(cause) = reset {
            self.reset(cause)
        }
        Ok(Some(event))
    }
    /// Advance a single guest instruction, then service newly due devices.
    /// There is deliberately no test here for a PC, screen or adapter state.
    #[inline]
    pub fn step(&mut self) -> Result<Event, StepError> {
        self.step_event().map(Option::unwrap_or_default)
    }
    /// Execute one slot when clocked. In standby only sample current
    /// wake requests, without advancing time. A retirement with no outward
    /// events returns None. Deadlines, wiring and interrupt acceptance
    /// run on every slot, including the last slot in any host budget.
    #[inline]
    pub fn step_event(&mut self) -> Result<Option<Event>, StepError> {
        if self.in_standby() {
            return self.advance_standby(self.cycles());
        }
        if self.read_wait.is_some() {
            return self.advance_bus_wait(u64::MAX);
        }
        match self.timing() {
            crate::Timing::Fixed => self.step_with::<false, false>(),
            crate::Timing::Core => self.step_with::<true, false>(),
            crate::Timing::Board => self.step_with::<true, true>(),
        }
    }
    #[inline]
    // Use one executor with compile-time switches. A bounded run
    // selects its cost policy once at entry, outside the inner loop.
    fn step_with<const TIMED: bool, const WAITS: bool>(
        &mut self,
    ) -> Result<Option<Event>, StepError> {
        let (result, cost) = if TIMED {
            let estimate = self.estimate.as_mut().unwrap();
            let config = if WAITS {
                self.board.mcu.sync_flash_buffers(&mut estimate.buffers);
                self.board.mcu.flash_read_config()
            } else {
                [0; 2]
            };
            let result =
                self.processor
                    .step_timed(&mut self.board, &mut self.cache, &mut estimate.pipeline);
            let cost = if result.is_ok() {
                estimate.charge::<WAITS>(config)
            } else {
                0
            };
            (result, cost)
        } else {
            // [ASSUMPTION CLOCK-01] Baseline of four active system
            // clocks per executed slot. Timing experiments are explicit.
            (
                self.processor.step_cached(&mut self.board, &mut self.cache),
                4,
            )
        };
        let exception = match result {
            Ok(event) => event,
            Err(StepError::Bus(fault)) if fault.kind == e200::FaultKind::WaitState => {
                self.read_wait = Some(fault);
                return Ok(Some(Event {
                    held_read: true,
                    ..Default::default()
                }));
            }
            Err(StepError::Checkstop(fault)) => return self.handle_checkstop(fault).map(Some),
            Err(other) => return Err(other),
        };
        if let Some(entry) = exception {
            self.exceptions += 1;
            self.last_exception = Some(entry);
        }
        if exception.is_none_or(crate::ExceptionEntry::completed) {
            self.retired += 1
        }
        let tick = self.board.tick(cost)?;
        let reset = self.board.mcu.reset_requested;
        let standby = tick.is_some() && self.in_standby();
        if standby {
            self.standby_entries += 1;
            self.last_standby = Some(self.cycles())
        }
        let interrupt = if !standby
            && reset.is_none()
            && exception.is_none()
            && self.processor.regs.msr & Registers::EXTERNAL_ENABLE != 0
        {
            self.board.mcu.interrupt()
        } else {
            None
        };
        if tick.is_none() && reset.is_none() && exception.is_none() && interrupt.is_none() {
            return Ok(None);
        }
        let mut event = Event {
            exception,
            standby,
            interrupt,
            reset,
            ..Event::default()
        };
        if let Some(tick) = tick {
            self.collect(&mut event, tick);
        }
        if let Some(cause) = reset {
            self.reset(cause)
        } else if let Some(n) = interrupt {
            if let Some(estimate) = &mut self.estimate {
                estimate.pipeline.flush()
            }
            if self.board.mcu.hardware_vectors() {
                self.processor.external_interrupt(n)
            } else {
                self.processor.software_vectored_interrupt()
            }
            self.interrupts += 1;
        }
        Ok(Some(event))
    }
    fn collect(&mut self, event: &mut Event, tick: mpc5606s::Tick) {
        event.scan = tick.frame_due;
        self.received += tick
            .traffic
            .iter()
            .filter(|e| {
                matches!(
                    e.outcome,
                    can::Outcome::Received
                        | can::Outcome::Overrun
                        | can::Outcome::Deferred
                        | can::Outcome::ResponseQueued
                )
            })
            .count() as u64;
        event.traffic = tick.traffic;
        event.transmitted = tick.transmitted;
        self.scans += u64::from(event.scan);
    }
    #[cold]
    fn handle_checkstop(&mut self, fault: e200::BusFault) -> Result<Event, StepError> {
        if self
            .last_checkstop
            .is_none_or(|previous| previous.tick != self.cycles() || previous.pc != self.regs().pc)
        {
            self.last_checkstop = Some(Checkstop {
                pc: self.regs().pc,
                msr: self.regs().msr,
                tick: self.cycles(),
                fault,
            });
            self.checkstops += 1;
        }
        if !self.board.mcu.checkstop_resets() {
            return Err(StepError::Checkstop(fault));
        }
        // [MODEL RESET-03] RGM checkstop reset is enabled on power-on.
        // Retire no instruction. No additional analog reset latency yet.
        self.reset(ResetCause::Checkstop);
        Ok(Event {
            reset: Some(ResetCause::Checkstop),
            ..Event::default()
        })
    }
    /// Stop at the first device event, execution-slot budget or time
    /// boundary. No instruction fusion. Any host observer that needs
    /// to see intermediate PCs can use step_event directly.
    #[inline(never)]
    pub fn run_to_event(
        &mut self,
        budget: u64,
        deadline: u64,
    ) -> Result<(u64, Option<Event>), StepError> {
        if self.read_wait.is_some() && budget > 0 && self.cycles() < deadline {
            return self.advance_bus_wait(deadline).map(|e| (0, e));
        }
        if self.in_standby() && budget > 0 && self.cycles() < deadline {
            return self.advance_standby(deadline).map(|e| (0, e));
        }
        match self.timing() {
            crate::Timing::Fixed => self.window::<false, false>(budget, deadline),
            crate::Timing::Core => self.window::<true, false>(budget, deadline),
            crate::Timing::Board => self.window::<true, true>(budget, deadline),
        }
    }
    #[inline(never)]
    fn window<const TIMED: bool, const WAITS: bool>(
        &mut self,
        budget: u64,
        deadline: u64,
    ) -> Result<(u64, Option<Event>), StepError> {
        let mut attempts = 0;
        while attempts < budget && self.cycles() < deadline {
            let event = self.step_with::<TIMED, WAITS>()?;
            attempts += 1;
            if event.is_some() {
                return Ok((attempts, event));
            }
        }
        Ok((attempts, None))
    }
    /// Run up to a finite slot budget. A halted clock ends this call.
    pub fn run(&mut self, count: u64) -> Result<(), StepError> {
        let mut remaining = count;
        while remaining != 0 && !self.in_standby() && !self.waiting_for_clock() {
            let (used, _) = self.run_to_event(remaining, u64::MAX)?;
            remaining -= used;
        }
        Ok(())
    }
}
