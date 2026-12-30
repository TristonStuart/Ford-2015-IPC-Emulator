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
    entry: u32,
    retired: u64,
    resets: u64,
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
            entry,
            retired: 0,
            resets: 0,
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
    pub fn set_eeprom_cycle_us(&mut self, us: u32) {
        self.board.chip.set_cycle_us(us)
    }
    pub fn trace_eeprom(&mut self, on: bool) {
        self.board.chip.set_tracing(on)
    }
    pub fn drain_eeprom(&mut self) -> impl Iterator<Item = crate::fr33::eeprom::Transaction> + '_ {
        self.board.chip.drain_transactions()
    }
    pub fn set_peer_ack(&mut self, bus: can::Channel, present: bool) {
        self.board.mcu.set_peer_ack(bus, present)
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
        self.last_reset = Some((self.cycles(), cause));
        self.resets += 1;
        self.board.reset(cause);
        self.processor = Processor::new(self.entry);
    }
    /// Advance a single guest instruction, then service newly due devices.
    /// There is deliberately no test here for a PC, screen or adapter state.
    #[inline]
    pub fn step(&mut self) -> Result<Event, StepError> {
        self.step_event().map(Option::unwrap_or_default)
    }
    /// Execute exactly one slot. An ordinary retirement with no outward
    /// events returns None. Deadlines, wiring and interrupt acceptance
    /// run on every slot, including the last slot in any host budget.
    #[inline]
    pub fn step_event(&mut self) -> Result<Option<Event>, StepError> {
        let exception = match self.processor.step_cached(&mut self.board, &mut self.cache) {
            Ok(event) => event,
            Err(StepError::Checkstop(fault)) => return self.handle_checkstop(fault).map(Some),
            Err(other) => return Err(other),
        };
        if let Some(entry) = exception {
            self.exceptions += 1;
            self.last_exception = Some(entry);
        } else {
            self.retired += 1;
        }
        // [ASSUMPTION CLOCK-01] Four active system clocks per instruction.
        let tick = self.board.tick(4)?;
        let reset = self.board.mcu.reset_requested;
        let interrupt = if reset.is_none()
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
            interrupt,
            reset,
            ..Event::default()
        };
        if let Some(tick) = tick {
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
        if let Some(cause) = reset {
            self.reset(cause)
        } else if let Some(n) = interrupt {
            if self.board.mcu.hardware_vectors() {
                self.processor.external_interrupt(n)
            } else {
                self.processor.software_vectored_interrupt()
            }
            self.interrupts += 1;
        }
        Ok(Some(event))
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
        let mut attempts = 0;
        while attempts < budget && self.cycles() < deadline {
            let event = self.step_event()?;
            attempts += 1;
            if event.is_some() {
                return Ok((attempts, event));
            }
        }
        Ok((attempts, None))
    }
    /// Run a finite budget regardless of the state of the display.
    pub fn run(&mut self, count: u64) -> Result<(), StepError> {
        for _ in 0..count {
            self.step_event()?;
        }
        Ok(())
    }
}
