//! [OBSERVER EVT-01] Selected transitions at visible bench boundaries.
//! The log is optional. It never changes scheduler deadlines, reads
//! guest registers with side effects or requests a single-step loop.
//! Frame, CAN, PC and interrupt detail remain separate traces.
use crate::Bench;
use debugger::{Position, Timeline};
use ipc_core::{
    BusOffHistory, Channel, ClockPhase, ExecutionError, FlashBank, FlashPhase, Machine, ResetCause,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition {
    pub kind: &'static str,
    pub reason: String,
    /// Event-specific numeric detail. Bus address, vector, wake mask,
    /// frequency, scan number or the relevant identifier.
    pub value: Option<u32>,
    /// An issuing PC is only available for instruction faults. The
    /// boundary PC may already point back at reset or into a handler.
    pub instruction: Option<u32>,
}
#[derive(Clone)]
pub struct Events {
    rows: Timeline<Transition>,
    resets: u64,
    checkstops: u64,
    exceptions: u64,
    standby: u64,
    clock: (ClockPhase, u32),
    display: Option<bool>,
    can: [BusOffHistory; 2],
    flash: [FlashPhase; 3],
    clock_wait: bool,
    graphics_due: Option<u64>,
}
fn position(m: &Machine) -> Position {
    Position {
        pc: m.regs().pc,
        tick: m.cycles(),
        retired: m.retired(),
    }
}
impl Events {
    pub fn history(&self) -> &Timeline<Transition> {
        &self.rows
    }
    fn new(b: &Bench, depth: usize) -> Self {
        let m = &b.machine;
        let p = m.board().peripherals();
        let mut rows = Timeline::new(depth);
        rows.push(
            m.cycles(),
            position(m),
            Transition {
                kind: "Observe",
                reason: "Begin".into(),
                value: Some(p.system_hz()),
                instruction: None,
            },
        );
        Self {
            rows,
            resets: m.resets(),
            checkstops: m.checkstops(),
            exceptions: m.exceptions(),
            standby: m.standby_entries(),
            clock: (p.clock_phase(), p.system_hz()),
            display: b.display.as_ref().map(|lcd| lcd.populated()),
            can: Channel::ALL.map(|ch| *p.bus_off_history(ch)),
            flash: FlashBank::ALL.map(|bank| p.flash_phase(bank)),
            clock_wait: m.waiting_for_clock(),
            graphics_due: p.graphics_device().deadline(),
        }
    }
    fn push(
        &mut self,
        pos: Position,
        tick: u64,
        kind: &'static str,
        reason: impl Into<String>,
        value: Option<u32>,
        instruction: Option<u32>,
    ) {
        self.rows.push(
            tick,
            pos,
            Transition {
                kind,
                reason: reason.into(),
                value,
                instruction,
            },
        )
    }
    fn wire(&mut self, pos: Position, ch: Channel, new: BusOffHistory) {
        let old = std::mem::replace(&mut self.can[ch as usize], new);
        let name = if ch == Channel::Can0 { "CAN0" } else { "CAN1" };
        if old.entries != new.entries
            && let Some(tick) = new.last_entry
        {
            self.push(pos, tick, name, "BusOff", None, None)
        }
        if let Some(tick) = new.last_exit
            && new.last_exit != old.last_exit
        {
            let reason = if new.mcu_resets != old.mcu_resets {
                "McuReset"
            } else if new.soft_resets != old.soft_resets {
                "ControllerReset"
            } else {
                "Recovered"
            };
            self.push(pos, tick, name, reason, None, None)
        }
    }
    pub(crate) fn sample(&mut self, m: &Machine, lcd: Option<bool>) {
        let pos = position(m);
        let p = m.board().peripherals();
        for channel in Channel::ALL {
            let history = p.bus_off_history(channel);
            if *history != self.can[channel as usize] {
                self.wire(pos, channel, *history)
            }
        }
        if self.checkstops != m.checkstops()
            && let Some(stop) = m.last_checkstop()
        {
            self.checkstops = m.checkstops();
            self.push(
                pos,
                stop.tick,
                "Checkstop",
                format!("{:?}", stop.fault.access),
                Some(stop.fault.address),
                Some(stop.pc),
            )
        }
        if self.exceptions != m.exceptions()
            && let Some(fault) = m.last_exception()
        {
            self.exceptions = m.exceptions();
            self.push(
                pos,
                pos.tick,
                "Exception",
                format!("{:?}", fault.kind),
                Some(fault.vector),
                Some(fault.pc),
            )
        }
        if self.standby != m.standby_entries()
            && let Some(tick) = m.last_standby()
        {
            self.standby = m.standby_entries();
            self.push(pos, tick, "Power", "Standby", None, None)
        }
        if self.resets != m.resets()
            && let Some((tick, cause)) = m.last_reset()
        {
            self.resets = m.resets();
            if cause == ResetCause::StandbyWake
                && let Some((when, flags)) = m.last_wake()
            {
                self.push(pos, when, "Power", "Wake", Some(flags), None)
            }
            self.push(pos, tick, "Reset", format!("{cause:?}"), Some(pos.pc), None)
        }
        if self.clock != (p.clock_phase(), p.system_hz()) {
            self.clock = (p.clock_phase(), p.system_hz());
            self.push(
                pos,
                pos.tick,
                "Clock",
                format!("{:?}", self.clock.0),
                Some(self.clock.1),
                None,
            )
        }
        if self.clock_wait != m.waiting_for_clock() {
            self.clock_wait = m.waiting_for_clock();
            let reason = if self.clock_wait {
                "ClockStopped"
            } else {
                "ClockWaitEnded"
            };
            self.push(pos, pos.tick, "Bus", reason, None, None)
        }
        if lcd != self.display {
            self.display = lcd;
            let name = match lcd {
                None => "Off",
                Some(false) => "Blank",
                Some(true) => "Populated",
            };
            self.push(pos, pos.tick, "LCD", name, Some(m.scans() as u32), None)
        }
        let nor = p.graphics_device();
        if self.graphics_due != nor.deadline() {
            let tick = if nor.deadline().is_some() {
                pos.tick
            } else {
                self.graphics_due.unwrap_or(pos.tick).min(pos.tick)
            };
            self.graphics_due = nor.deadline();
            self.push(pos, tick, "Graphics", nor.phase().name(), None, None)
        }
        for bank in FlashBank::ALL {
            let phase = p.flash_phase(bank);
            if self.flash[bank as usize] != phase {
                self.flash[bank as usize] = phase;
                let kind = match bank {
                    FlashBank::Code0 => "Code0",
                    FlashBank::Code1 => "Code1",
                    FlashBank::Data => "DFlash",
                };
                self.push(pos, pos.tick, kind, format!("{phase:?}"), None, None)
            }
        }
    }
    pub(crate) fn fault(&mut self, m: &Machine, e: &ExecutionError) {
        let pos = position(m);
        let (why, value) = match e {
            ExecutionError::Checkstop(_) => return,
            ExecutionError::Bus(f) => (format!("{:?}", f.kind), Some(f.address)),
            ExecutionError::UnknownInstruction { .. } => ("UnknownInstruction".to_string(), None),
            ExecutionError::MissingIdentity(n) => {
                ("MissingIdentity".to_string(), Some((*n).into()))
            }
            ExecutionError::UnsupportedRegister(n) => {
                ("UnsupportedRegister".to_string(), Some((*n).into()))
            }
            ExecutionError::UndefinedDivision => ("UndefinedDivision".to_string(), None),
        };
        self.push(pos, pos.tick, "ModelStop", why, value, Some(pos.pc))
    }
}
impl Bench {
    /// A zero limit clears history and stops observation. Re-enabling
    /// begins a new sequence at the current position.
    pub fn set_event_depth(&mut self, depth: usize) {
        if depth == 0 {
            self.events = None
        } else if let Some(log) = &mut self.events {
            log.rows.set_limit(depth)
        } else {
            self.events = Some(Box::new(Events::new(self, depth)))
        }
    }
    pub fn event_history(&self) -> Option<&Timeline<Transition>> {
        self.events.as_ref().map(|s| s.history())
    }
    pub(crate) fn sample_events(&mut self) {
        if let Some(log) = &mut self.events {
            log.sample(&self.machine, self.display.as_ref().map(|f| f.populated()))
        }
    }
}
