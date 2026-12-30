//! Local desktop/automation protocol over stdin and stdout. The caller
//! chooses the experiment and cadence. No UI code runs inside the CPU.
mod controls;
mod devices;
mod packet;
use crate::Bench;
use std::io::{BufRead, Write};
/// [OBSERVER DBG-01] Bound the interactive metadata per reply. CLI
/// reporting outside the session protocol has no equivalent cap.
pub const HISTORY_LIMIT: usize = 4096;
/// [OBSERVER EVT-01] Retained events share the reply header. This
/// host limit does not constrain direct library or batch observations.
pub const EVENT_LIMIT: usize = 256;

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
pub use packet::Reply;
/// A host can drive exactly the same state machine as the stdin worker
/// without opening a process or decoding a binary packet.
pub enum Update<'a> {
    Pending,
    Quit,
    Reply(Reply<'a>),
}
pub struct Session {
    runtime: Runtime,
    saved: Option<Runtime>,
    last_scan: Option<u64>,
    // These are host requests, deliberately outside the checkpoint.
    chip_request: Option<Snapshot>,
    csv: bool,
    devices: bool,
    mycolor: bool,
}
impl Session {
    pub fn new(mut bench: Bench) -> Self {
        bench.traffic = Some(Vec::new());
        Self {
            runtime: Runtime {
                bench,
                wheel: Default::default(),
                failure: None,
            },
            saved: None,
            last_scan: None,
            chip_request: None,
            csv: false,
            devices: false,
            mycolor: false,
        }
    }
    pub fn bench(&self) -> &Bench {
        &self.runtime.bench
    }
    pub fn into_bench(self) -> Bench {
        self.runtime.bench
    }
    pub fn submit(&mut self, line: &str) -> Result<Update<'_>, String> {
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        match parts.as_slice() {
            [] => {}
            ["quit"] => return Ok(Update::Quit),
            ["save"] => {
                let mut copy = self.runtime.clone();
                copy.bench.traffic = Some(Vec::new());
                // A live serial peer is external to the saved board.
                copy.bench.adapter = None;
                self.saved = Some(copy);
            }
            ["restore"] => {
                self.runtime = self.saved.clone().ok_or("no checkpoint")?;
                self.last_scan = None;
            }
            ["lcd"] => self.last_scan = None,
            ["csv"] => self.csv = true,
            ["devices", "on"] => self.devices = true,
            ["devices", "off"] => self.devices = false,
            ["mycolor", "on"] => self.mycolor = true,
            ["mycolor", "off"] => self.mycolor = false,
            ["chip", polarity] => {
                if self.chip_request.is_some() {
                    return Err("one chip request per reply".into());
                }
                self.chip_request = Some(match *polarity {
                    "physical" => Snapshot::Eeprom(images::Encoding::Physical),
                    "logical" => Snapshot::Eeprom(images::Encoding::Logical),
                    "dflash" => Snapshot::DataFlash,
                    _ => return Err("expected chip physical, logical or dflash".into()),
                });
            }
            ["ft", "open"] | ["ft", "open", "0" | "1"] => {
                // [ASSUMPTION FT-07] The FR33 client uses pins 3/11 at
                // 500 kbit/s. CAN1 is the IPC's active controller. Keep
                // the legacy direct 6/14 connection, with no forwarding
                // or ID-specific rerouting between simulator wires.
                let pins_3_11 = if parts.get(2) == Some(&"0") {
                    ipc_core::Channel::Can0
                } else {
                    ipc_core::Channel::Can1
                };
                self.runtime.bench.adapter =
                    Some(Box::new(obdx_ft::Adapter::with_wiring(obdx_ft::Wiring {
                        pins_3_11,
                        ..Default::default()
                    })));
                self.runtime.bench.rate_rejections = 0;
            }
            ["ft", "close"] => self.runtime.bench.adapter = None,
            ["ft", data] => {
                if !data.is_ascii() || !data.len().is_multiple_of(2) {
                    return Err("invalid FT bytes".into());
                }
                let bytes = (0..data.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&data[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "invalid FT bytes")?;
                self.runtime.bench.serial_input(&bytes)?;
            }
            _ => {
                if self.runtime.command(&parts)? {
                    let reply = self
                        .runtime
                        .packet(
                            &mut self.last_scan,
                            self.saved.is_some(),
                            self.chip_request.take(),
                            std::mem::take(&mut self.csv),
                            self.devices,
                            self.mycolor,
                        )
                        .map_err(|e| e.to_string())?;
                    return Ok(Update::Reply(reply));
                }
            }
        }
        Ok(Update::Pending)
    }
}

pub fn serve(bench: Bench, reader: impl BufRead, writer: impl Write) -> Result<(), String> {
    serve_recorded(bench, reader, writer, None).map(|_| ())
}
/// A streaming report captures completed attempts from both wires at
/// each reply boundary. The writer is external to guest checkpoints.
pub fn serve_recorded(
    bench: Bench,
    reader: impl BufRead,
    mut writer: impl Write,
    mut report: Option<&mut dyn Write>,
) -> Result<Bench, String> {
    if let Some(output) = report.as_mut() {
        ipc_core::write_can_csv(output, &[], true)
            .and_then(|()| output.flush())
            .map_err(|e| format!("CAN report: {e}"))?;
    }
    let mut session = Session::new(bench);
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        match session.submit(&line)? {
            Update::Pending => {}
            Update::Quit => break,
            Update::Reply(reply) => {
                if let Some(output) = report.as_mut() {
                    ipc_core::write_can_csv(output, &reply.traffic, false)
                        .and_then(|()| output.flush())
                        .map_err(|e| format!("CAN report: {e}"))?;
                }
                reply.write_to(&mut writer).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(session.into_bench())
}
