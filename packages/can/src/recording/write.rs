//! Canonical, replayable CAN report. The two desktop paths and the
//! standalone bench use the same column order and frame serialization.
use super::HEADER;
use crate::{Sender, Traffic};
use std::io::{self, Write};

pub fn write_csv(
    out: &mut (impl Write + ?Sized),
    events: &[Traffic],
    include_header: bool,
) -> io::Result<()> {
    if include_header {
        writeln!(out, "{HEADER}")?
    }
    for event in events {
        let tx = event.transfer;
        let f = tx.frame;
        let format = if f.is_extended() {
            "extended"
        } else {
            "standard"
        };
        let sender = match tx.sender {
            Sender::Controller(_) => "ipc",
            Sender::Vehicle => "vehicle",
            Sender::Adapter => "adapter",
            Sender::Recorded => "recorded",
        };
        write!(
            out,
            "{},{},{},{sender},{},{},{:#x},{format},{},{},",
            tx.start,
            tx.end,
            event.channel as u8,
            tx.rate,
            event.controller_hz,
            f.id(),
            u8::from(f.is_remote()),
            f.dlc()
        )?;
        for b in f.data() {
            write!(out, "{b:02X}")?;
        }
        write!(out, ",")?;
        if let Some(n) = event.mailbox {
            write!(out, "{n}")?;
        }
        writeln!(out, ",{:?}", event.outcome)?;
    }
    Ok(())
}
