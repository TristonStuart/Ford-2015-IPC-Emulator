//! Outputs belong to the invoking host. A script supplies labels, never
//! file paths. Keep each run in a new private directory.
use super::sample::Sample;
use crate::output;
use std::{
    fs::{DirBuilder, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(crate) struct Artifacts {
    directory: PathBuf,
    timeline: File,
}
impl Artifacts {
    pub fn create(path: &Path) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            DirBuilder::new().mode(0o700).create(path)?;
        }
        #[cfg(not(unix))]
        DirBuilder::new().create(path)?;
        let mut timeline = output::private_output(&path.join("timeline.tsv"))?;
        writeln!(timeline, "line\t{}", COLUMNS.join("\t"))?;
        Ok(Self {
            directory: path.to_owned(),
            timeline,
        })
    }
    pub(super) fn failure(&self, why: &str, sample: Option<&Sample>) -> io::Result<()> {
        let mut f = output::private_output(&self.directory.join("failure.txt"))?;
        writeln!(f, "{why}")?;
        if let Some(sample) = sample {
            for (key, value) in &sample.fields {
                writeln!(f, "{key}={value}")?
            }
            if let Some(frame) = &sample.panel {
                output::screen(frame, &self.directory.join("failure.bmp"))?
            }
        }
        Ok(())
    }
    pub(super) fn record(&mut self, line: usize, sample: &Sample) -> io::Result<()> {
        write!(self.timeline, "{line}")?;
        for field in COLUMNS {
            let value = sample.fields.get(*field).map_or("", String::as_str);
            write!(self.timeline, "\t{value}")?
        }
        writeln!(self.timeline)
    }
    pub(super) fn capture(&self, index: usize, label: &str, sample: &Sample) -> io::Result<()> {
        let path = |suffix: &str| self.directory.join(format!("{index:03}-{label}.{suffix}"));
        let mut report = output::private_output(&path("txt"))?;
        for (k, v) in &sample.fields {
            writeln!(report, "{k}={v}")?
        }
        if let Some(fault) = &sample.fault {
            writeln!(report, "failure={fault}")?
        }
        if let Some(image) = &sample.panel {
            output::screen(image, &path("bmp"))?
        }
        if let Some(chip) = &sample.chip {
            output::private_output(&path("bin"))?.write_all(chip)?
        }
        if let Some(csv) = &sample.report {
            output::private_output(&path("csv"))?.write_all(csv)?
        }
        Ok(())
    }
}
const COLUMNS: &[&str] = &[
    "tick",
    "ops",
    "pc",
    "region",
    "phase",
    "hz",
    "standby",
    "sleeps",
    "scans",
    "width",
    "height",
    "populated",
    "resets",
    "reset",
    "stops",
    "exceptions",
    "irq",
    "rows",
    "tx1",
    "rx1",
    "lamps",
    "m0",
    "m1",
    "m2",
    "m3",
    "reads",
    "writes",
    "unknown",
    "disputed",
    "assumed",
    "stopped",
    "modelStop",
];
