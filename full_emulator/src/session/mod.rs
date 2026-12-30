//! Local desktop/automation protocol over stdin and stdout. The caller
//! chooses the experiment and cadence. No UI code runs inside the CPU.
mod controls;
mod packet;
use crate::Bench;
use std::io::{BufRead, Write};
/// [OBSERVER DBG-01] Bound the interactive metadata per reply. CLI
/// reporting outside the session protocol has no equivalent cap.
pub const HISTORY_LIMIT: usize = 4096;

#[derive(Clone)]
struct Runtime {
    bench: Bench,
    wheel: controls::Wheel,
    failure: Option<String>,
}
impl Runtime {
    fn advance(&mut self, ms: u32) {
        if self.failure.is_some() {
            return;
        }
        for _ in 0..ms {
            if let Some(v) = &mut self.bench.vehicle {
                self.wheel
                    .sample(v, self.bench.machine.cycles() / ipc_core::CYCLES_PER_MS);
            }
            match self.bench.run_ms(1) {
                Ok(crate::Progress::Stopped) => break,
                Ok(_) => {}
                Err(e) => {
                    self.failure = Some(format!("{e:?}"));
                    break;
                }
            }
        }
    }
}
pub fn serve(mut bench: Bench, reader: impl BufRead, mut writer: impl Write) -> Result<(), String> {
    bench.traffic = Some(Vec::new());
    let mut runtime = Runtime {
        bench,
        wheel: Default::default(),
        failure: None,
    };
    let mut saved = None;
    let mut last_scan = None;
    // Export requests belong to the host. Restoring a guest checkpoint
    // cannot replay an earlier file request.
    let mut chip_request = None;
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        match parts.as_slice() {
            [] => continue,
            ["quit"] => break,
            ["save"] => {
                let mut copy = runtime.clone();
                copy.bench.traffic = Some(Vec::new());
                // A live serial peer is external to the saved board.
                copy.bench.adapter = None;
                saved = Some(copy);
            }
            ["restore"] => {
                runtime = saved.clone().ok_or("no checkpoint")?;
                last_scan = None;
            }
            ["lcd"] => last_scan = None,
            ["chip", polarity] => {
                if chip_request.is_some() {
                    return Err("one chip request per reply".into());
                }
                chip_request = Some(match *polarity {
                    "physical" => images::Encoding::Physical,
                    "logical" => images::Encoding::Logical,
                    _ => return Err("expected chip physical or chip logical".into()),
                });
            }
            ["ft", "open"] => {
                runtime.bench.adapter = Some(Box::default());
                runtime.bench.rate_rejections = 0;
            }
            ["ft", "close"] => runtime.bench.adapter = None,
            ["ft", data] => {
                if !data.is_ascii() || !data.len().is_multiple_of(2) {
                    return Err("invalid FT bytes".into());
                }
                let bytes = (0..data.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&data[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "invalid FT bytes")?;
                runtime.bench.serial_input(&bytes)?;
            }
            _ => {
                if runtime.command(&parts)? {
                    runtime
                        .packet(
                            &mut writer,
                            &mut last_scan,
                            saved.is_some(),
                            chip_request.take(),
                        )
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}
