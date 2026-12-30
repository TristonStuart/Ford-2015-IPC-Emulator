use crate::Pacing;
use debugger::Trace;
use display::Framebuffer;
use ipc_core::{CYCLES_PER_MS, Machine};
use vehicle::Vehicle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Budget,
    PopulatedFrame,
}
pub struct Bench {
    pub machine: Machine,
    pub vehicle: Option<Vehicle>,
    pub trace: Option<Trace>,
    pub display: Option<Framebuffer>,
    pub pacing: Pacing,
    pub sent: u64,
    pub first_lcd: Option<u64>,
    next_sample: u64,
}
impl Bench {
    pub fn new(machine: Machine) -> Self {
        Self {
            machine,
            vehicle: None,
            trace: None,
            display: None,
            pacing: Pacing::Free,
            sent: 0,
            first_lcd: None,
            next_sample: 0,
        }
    }
    /// Run exactly the supplied number of instructions unless the caller
    /// requests a display capture or the CPU reports a model gap.
    pub fn run(
        &mut self,
        budget: u64,
        stop_on_frame: bool,
    ) -> Result<Progress, ipc_core::ExecutionError> {
        for _ in 0..budget {
            let m = &mut self.machine;
            if m.cycles() >= self.next_sample {
                let ms = m.cycles() / CYCLES_PER_MS;
                if let Some(v) = &self.vehicle {
                    if ms % 40 == 28 {
                        m.drive_pin(0x7d, v.ignition && v.speed_centi_kph != 0)
                    }
                    if let Some(f) = v.frame(ms) {
                        m.receive(f);
                    }
                }
                self.pacing.wait(m.cycles());
                self.next_sample = (ms + 1) * CYCLES_PER_MS;
            }
            if let Some(trace) = &mut self.trace {
                trace.observe(m.regs(), m.retired(), m.cycles())
            }
            let event = m.step()?;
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
