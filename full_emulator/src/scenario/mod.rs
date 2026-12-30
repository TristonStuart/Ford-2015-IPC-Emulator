//! Plain-text test host. All machine, serial and vehicle commands go
//! through the same Session as the desktop. Only this host understands
//! captures and comparisons. Scripts cannot choose host file paths.
mod files;
mod sample;
pub(crate) use files::Artifacts;
use full_emulator::{
    Bench,
    session::{Session, Update},
};
use sample::{Captures, Sample};
use std::io::Write;

struct Test {
    session: Session,
    last: Option<Sample>,
    prior: Captures,
    files: Option<Artifacts>,
    replies: usize,
    checks: usize,
    expected_stop: bool,
}
impl Test {
    fn latest(&self) -> Result<&Sample, String> {
        self.last
            .as_ref()
            .ok_or("run or step before capturing or comparing state".to_owned())
    }
    fn check_failure(&self) -> Result<(), String> {
        if !self.expected_stop
            && let Some(failure) = self.last.as_ref().and_then(|s| s.fault.as_ref())
        {
            return Err(format!("unexpected model stop: {failure}"));
        }
        Ok(())
    }
    fn capture(&mut self, name: &str) -> Result<(), String> {
        // [RESTRICTION SCRIPT-01] Capture labels are single filename
        // components. No script-selected directories or replacement.
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("capture names use ASCII letters, digits, underscores and hyphens".into());
        }
        if self.prior.contains_key(name) {
            return Err(format!("duplicate capture '{name}'"));
        }
        let observation = self.latest()?.clone();
        if let Some(ref files) = self.files {
            files
                .capture(self.prior.len() + 1, name, &observation)
                .map_err(|e| format!("capture {name}: {e}"))?;
        }
        println!("Capture {name}   {}", observation.summary());
        self.prior.insert(name.into(), observation);
        Ok(())
    }
    fn line(
        &mut self,
        n: usize,
        cmd: &str,
        report: &mut Option<&mut dyn Write>,
    ) -> Result<bool, String> {
        let words: Vec<_> = cmd.split_ascii_whitespace().collect();
        match words.as_slice() {
            ["capture", name] => self.capture(name)?,
            ["capture", ..] => return Err("expected capture NAME".into()),
            ["expect", field, op, rhs] => {
                let sample = self.latest()?;
                sample
                    .check(field, op, rhs, &self.prior)
                    .map_err(|e| format!("{e} at {}", sample.summary()))?;
                if *field == "modelStop" && *op == "==" && sample.fault.is_some() {
                    self.expected_stop = true
                }
                self.checks += 1;
            }
            ["expect", ..] => return Err("expected expect FIELD OP VALUE".into()),
            _ => {
                self.check_failure()?;
                match self.session.submit(cmd)? {
                    Update::Quit => return Ok(false),
                    Update::Pending => self.last = None,
                    Update::Reply(r) => {
                        self.expected_stop = false;
                        if let Some(output) = report.as_mut() {
                            ipc_core::write_can_csv(output, &r.traffic, false)
                                .and_then(|()| output.flush())
                                .map_err(|e| format!("CAN report: {e}"))?;
                        }
                        let sample = Sample::from_reply(r);
                        if let Some(files) = &mut self.files {
                            files
                                .record(n, &sample)
                                .map_err(|e| format!("timeline: {e}"))?;
                        }
                        println!("Line {n}   {cmd}   {}", sample.summary());
                        if let Some(error) = &sample.fault {
                            println!("MODEL STOP   {error}")
                        }
                        self.last = Some(sample);
                        self.replies += 1;
                    }
                }
            }
        }
        Ok(true)
    }
}
impl Test {
    fn execute(&mut self, source: &str, mut report: Option<&mut dyn Write>) -> Result<(), String> {
        if let Some(output) = report.as_mut() {
            ipc_core::write_can_csv(output, &[], true)
                .and_then(|()| output.flush())
                .map_err(|e| format!("CAN report: {e}"))?;
        }
        let mut finished = false;
        for (i, raw) in source.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let n = i + 1;
            if finished {
                return Err(format!("line {n}: unexpected input after quit"));
            }
            finished = !self
                .line(n, line, &mut report)
                .map_err(|e| format!("line {n}: {e}"))?;
        }
        if self.replies == 0 {
            return Err("scenario has no run or step".into());
        }
        self.check_failure()?;
        println!(
            "{} scenario   {} replies   {} captures   {} checks",
            if self.checks > 0 { "PASS" } else { "Completed" },
            self.replies,
            self.prior.len(),
            self.checks
        );
        Ok(())
    }
}
/// Keep the final board available for normal exports, even when a
/// script expectation failed. The verdict still sets the process status.
pub(crate) fn run(
    bench: Bench,
    source: &str,
    files: Option<Artifacts>,
    report: Option<&mut dyn Write>,
) -> (Bench, Result<(), String>) {
    let mut test = Test {
        session: Session::new(bench),
        last: None,
        prior: Captures::new(),
        files,
        replies: 0,
        checks: 0,
        expected_stop: false,
    };
    let mut verdict = test.execute(source, report);
    if let (Err(why), Some(files)) = (&verdict, &test.files)
        && let Err(e) = files.failure(why, test.last.as_ref())
    {
        verdict = Err(format!("{why}. Could not save failure state: {e}"))
    }
    (test.session.into_bench(), verdict)
}
