//! Command-line host for batch, scenario and desktop worker sessions.
//! Keep option ownership here. The portable Bench API has no CLI types.
mod arguments;
mod batch;
mod files;
mod session;
mod setup;

use files::Reports;
use images::{Boot, Slot};
use ipc_core::{Channel, ClockConfig, Coverage, Identity, Timing};
use std::{collections::BTreeSet, ffi::OsString, path::PathBuf};
use vehicle::Button;

#[derive(Default, Debug, PartialEq, Eq)]
enum Action {
    #[default]
    Run,
    Check,
    Session,
    Scenario(PathBuf),
}

enum Source {
    File {
        slot: Slot,
        path: PathBuf,
        as_built: bool,
    },
    GtExample,
}

#[derive(Default)]
struct Hardware {
    application_only: bool,
    coverage: Coverage,
    clocks: ClockConfig,
    timing: Timing,
    identity: Identity,
    eeprom_us: Option<u32>,
    fixtures: BTreeSet<(usize, u8)>,
    led_pair: bool,
    no_cache: bool,
}
impl Hardware {
    fn boot(&self) -> Boot {
        if self.application_only {
            Boot::Application
        } else {
            Boot::Reset
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum KeyOff {
    QuietAfter(u32),
    StayActive,
}

#[derive(Default)]
struct Environment {
    silent: bool,
    dimmer: Option<u8>,
    key_off: Option<KeyOff>,
    rates: [Option<u32>; 2],
    no_ack: [bool; 2],
    tx_fault: [bool; 2],
    recording: Option<PathBuf>,
    route: Option<Channel>,
    mix: bool,
}

#[derive(Default)]
struct Execution {
    steps: Option<u64>,
    duration: Option<u32>,
    until_screen: bool,
    idle: u32,
    keys: Vec<Button>,
    speed: Option<f64>,
    trace_aj: bool,
    trace_clocks: bool,
    regions: bool,
    boot_status: bool,
    target: Option<debugger::Target>,
    history: usize,
    events: Option<usize>,
}

#[derive(Default)]
struct Options {
    action: Action,
    sources: Vec<Source>,
    hardware: Hardware,
    env: Environment,
    run: Execution,
    reports: Reports,
}

impl Options {
    fn synthetic(&self) -> bool {
        self.sources.is_empty()
    }
    fn validate(&mut self) -> Result<(), String> {
        let synthetic = self.synthetic();
        let run = &mut self.run;
        let env = &mut self.env;
        let scripted = matches!(self.action, Action::Scenario(_));
        if self.reports.artifacts.is_some() && !scripted {
            return Err("--artifacts requires --scenario".into());
        }
        if scripted
            && (run.duration.is_some()
                || run.steps.is_some()
                || run.until_screen
                || run.idle != 0
                || !run.keys.is_empty())
        {
            return Err("put run, step and wheel commands in the scenario".into());
        }
        if run.steps.is_some() && run.duration.is_some() {
            return Err("choose either --steps or --run-ms".into());
        }
        if run.steps.is_none() && run.duration.is_none() && self.hardware.timing != Timing::Fixed {
            run.duration = Some(4000);
        }
        if synthetic {
            if self.hardware.application_only {
                return Err("application-only mode requires --exe".into());
            }
            env.silent = true;
            if run.target.is_none() {
                run.until_screen = true
            }
        }
        if env.recording.is_none() && (env.mix || env.route.is_some()) {
            return Err("--mix-vehicle and --replay-on require --replay-can".into());
        }
        if env.mix && env.silent {
            return Err("mixing a CAN recording requires the virtual vehicle".into());
        }
        let generated = !env.silent && (env.recording.is_none() || env.mix);
        if !generated && (run.idle != 0 || !run.keys.is_empty()) {
            return Err("wheel and idle inputs require the virtual vehicle".into());
        }
        if (scripted || self.action == Action::Session)
            && run.history > full_emulator::session::HISTORY_LIMIT
        {
            return Err("session history supports up to 4096 instruction positions".into());
        }
        if self.reports.events.is_some() {
            if run.events == Some(0) {
                return Err("choose a positive --events count for an event report".into());
            }
            run.events
                .get_or_insert(full_emulator::session::EVENT_LIMIT);
        }
        if (scripted || self.action == Action::Session)
            && run.events.unwrap_or_default() > full_emulator::session::EVENT_LIMIT
        {
            return Err("sessions support up to 256 system events per reply".into());
        }
        if !self.hardware.led_pair && self.reports.lighting.is_some() {
            return Err("--lighting-report requires --led-pair".into());
        }
        if env.dimmer.is_some() && !generated {
            return Err("--dimmer requires generated vehicle traffic".into());
        }
        if self.action == Action::Session && run.trace_clocks {
            return Err("use session metadata for clock observations".into());
        }
        if env.silent && env.key_off.is_some() {
            return Err("--quiet-after-ms requires the virtual vehicle".into());
        }
        Ok(())
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut args = args.peekable();
    if args.peek().is_some_and(|a| a == "--version" || a == "-V") {
        if args.nth(1).is_some() {
            return Err("Use --version on its own.".into());
        }
        println!("Ford-2015-IPC-Emulator {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let Some(mut options) = arguments::parse(args)? else {
        print!("{}", include_str!("cli/help.txt"));
        return Ok(());
    };
    options.validate()?;
    let bench = setup::prepare(&options)?;
    match &options.action {
        Action::Check => Ok(()),
        Action::Session => session::serve(bench, &options, None),
        Action::Scenario(path) => session::serve(bench, &options, Some(path)),
        Action::Run => batch::run(bench, &options),
    }
}
