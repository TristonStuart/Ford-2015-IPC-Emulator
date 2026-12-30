//! Local desktop/automation protocol over stdin and stdout. The caller
//! chooses the experiment and cadence. No UI code runs inside the CPU.
mod controls;
mod packet;
use crate::Bench;
use std::io::{BufRead, Write};
/// [OBSERVER DBG-01] Bound the interactive metadata per reply. CLI
/// reporting outside the session protocol has no equivalent cap.
pub const HISTORY_LIMIT: usize = 4096;

#[derive(Clone, Copy)]
enum Snapshot {
    Eeprom(images::Encoding),
    DataFlash,
}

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
                    self.failure = Some(crate::execution_issue(e));
                    break;
                }
            }
        }
    }
}
pub fn serve(bench: Bench, reader: impl BufRead, writer: impl Write) -> Result<(), String> {
    serve_recorded(bench, reader, writer, None).map(|_| ())
}
/// A streaming report captures completed attempts from both wires at
/// each reply boundary. The writer is external to guest checkpoints.
pub fn serve_recorded(
    mut bench: Bench,
    reader: impl BufRead,
    mut writer: impl Write,
    mut report: Option<&mut dyn Write>,
) -> Result<Bench, String> {
    if let Some(output) = report.as_mut() {
        ipc_core::write_can_csv(output, &[], true)
            .and_then(|()| output.flush())
            .map_err(|e| format!("CAN report: {e}"))?;
    }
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
    let mut csv = false;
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
            ["csv"] => csv = true,
            ["chip", polarity] => {
                if chip_request.is_some() {
                    return Err("one chip request per reply".into());
                }
                chip_request = Some(match *polarity {
                    "physical" => Snapshot::Eeprom(images::Encoding::Physical),
                    "logical" => Snapshot::Eeprom(images::Encoding::Logical),
                    "dflash" => Snapshot::DataFlash,
                    _ => return Err("expected chip physical, logical or dflash".into()),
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
                    if let Some(output) = report.as_mut() {
                        let events = runtime.bench.traffic.as_deref().unwrap_or_default();
                        ipc_core::write_can_csv(output, events, false)
                            .and_then(|()| output.flush())
                            .map_err(|e| format!("CAN report: {e}"))?;
                    }
                    runtime
                        .packet(
                            &mut writer,
                            &mut last_scan,
                            saved.is_some(),
                            chip_request.take(),
                            std::mem::take(&mut csv),
                        )
                        .map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(runtime.bench)
}
