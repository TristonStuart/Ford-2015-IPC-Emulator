//! Run a text scenario or the streaming session protocol used by the
//! desktop. Both delegate guest operations to full_emulator::session.
use super::{Options, setup};
use crate::{output, scenario};
use full_emulator::Bench;
use std::{
    io::{self, Write},
    path::Path,
};
fn source(path: &Path) -> io::Result<String> {
    if path == Path::new("-") {
        io::read_to_string(io::stdin().lock())
    } else {
        std::fs::read_to_string(path)
    }
}
pub(super) fn serve(mut bench: Bench, opts: &Options, path: Option<&Path>) -> Result<(), String> {
    let out = &opts.reports;
    let script = path
        .map(source)
        .transpose()
        .map_err(|e| format!("scenario input: {e}"))?;
    let files = out
        .artifacts
        .as_deref()
        .map(scenario::Artifacts::create)
        .transpose()
        .map_err(|e| format!("choose a new artifact directory: {e}"))?;
    let mut stream = out
        .can
        .as_ref()
        .map(|p| output::private_output(p).map(io::BufWriter::new))
        .transpose()
        .map_err(|e| format!("CAN report: {e}"))?;
    let report = stream.as_mut().map(|s| s as &mut dyn Write);
    let (last, verdict) = if let Some(text) = script {
        setup::observation(&mut bench, opts)?;
        let hw = &opts.hardware;
        println!(
            "Scenario   {:?}   {:?}   {}",
            hw.boot(),
            hw.coverage,
            hw.timing.name()
        );
        let (last, result) = scenario::run(bench, &text, files, report);
        output::report(&last);
        if last.debug.hit().is_some() || opts.run.history > 0 {
            output::debug(&last)
        }
        (last, result)
    } else {
        let last = full_emulator::session::serve_recorded(
            bench,
            io::stdin().lock(),
            io::stdout().lock(),
            report,
        )?;
        (last, Ok(()))
    };
    out.devices(&last)?;
    out.storage(&last, false)?;
    out.screen(&last)?;
    verdict
}
