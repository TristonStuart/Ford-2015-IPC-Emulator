use crate::fr33::Board;
use can::Frame;
use e200::{Processor, Registers, StepError};
use images::{Boot, ImageError, ImageSet};
use mpc5606s::{Coverage, ResetCause};

#[derive(Default, Debug)]
pub struct Event {
    pub scan: bool,
    pub reset: Option<ResetCause>,
    pub interrupt: Option<u16>,
    pub transmitted: Vec<Frame>,
}
pub struct Machine {
    board: Board,
    processor: Processor,
    entry: u32,
    retired: u64,
    resets: u64,
    last_reset: Option<(u64, ResetCause)>,
    interrupts: u64,
    scans: u64,
    received: u64,
}
impl Machine {
    pub fn new(images: &ImageSet, boot: Boot, coverage: Coverage) -> Result<Self, ImageError> {
        let entry = images.entry(boot)?;
        Ok(Self {
            board: Board::new(images, coverage),
            processor: Processor::new(entry),
            entry,
            retired: 0,
            resets: 0,
            last_reset: None,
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
    pub fn cycles(&self) -> u64 {
        self.board.cycles()
    }
    pub fn retired(&self) -> u64 {
        self.retired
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
    pub fn drive_pin(&mut self, pin: u8, high: bool) {
        self.board.set_input_pin(pin, high)
    }
    pub fn receive(&mut self, f: Frame) -> bool {
        let accepted = self.board.mcu.receive(f, self.board.now);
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
        self.board.reset();
        self.processor = Processor::new(self.entry);
    }
    /// Advance a single guest instruction, then service newly due devices.
    /// There is deliberately no test here for a PC, screen or adapter state.
    #[inline]
    pub fn step(&mut self) -> Result<Event, StepError> {
        self.processor.step(&mut self.board)?;
        self.retired += 1;
        let mut event = Event::default();
        // [ASSUMPTION CLOCK-01] 64 MHz, fixed four clocks per instruction.
        if let Some(tick) = self.board.tick(4) {
            event.scan = tick.frame_due;
            event.transmitted = tick.transmitted;
            self.scans += u64::from(event.scan);
        }
        if let Some(cause) = self.board.mcu.reset_requested {
            self.reset(cause);
            event.reset = Some(cause);
        } else if self.processor.regs.msr & Registers::EXTERNAL_ENABLE != 0
            && let Some(n) = self.board.mcu.interrupt()
        {
            self.processor.external_interrupt(n);
            event.interrupt = Some(n);
            self.interrupts += 1;
        }
        Ok(event)
    }
    /// Run a finite budget regardless of the state of the display.
    pub fn run(&mut self, count: u64) -> Result<(), StepError> {
        for _ in 0..count {
            self.step()?;
        }
        Ok(())
    }
}
