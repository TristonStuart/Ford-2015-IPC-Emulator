//! Offline input for a classic CAN wire. A recording supplies attempts
//! at observed times. It cannot complete a mailbox or grant a CPU state.
mod parse;
mod write;
use crate::{Channel, Frame, Node};
pub use parse::{Format, HEADER, ParseError};
use std::{io::BufRead, sync::Arc};
pub use write::write_csv;

/// A release time is relative to the start of a recording, in reference
/// ticks. Arbitration, bit stuffing and intermission can delay a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub tick: u64,
    pub source: Node,
    pub frame: Frame,
}

#[derive(Clone, Debug)]
pub struct Recording {
    pub format: Format,
    pub excluded_ipc: usize,
    tracks: [Arc<[Sample]>; 2],
    rates: [Option<u32>; 2],
}
impl Recording {
    /// CSV tick values already use this wire's time base. Text timestamps
    /// are converted from decimal seconds without floating-point rounding.
    pub fn parse(reader: impl BufRead, hz: u64) -> Result<Self, ParseError> {
        parse::read(reader, hz)
    }
    pub fn samples(&self, bus: Channel) -> &[Sample] {
        &self.tracks[bus as usize]
    }
    pub fn rate(&self, bus: Channel) -> Option<u32> {
        self.rates[bus as usize]
    }
    pub fn len(&self) -> usize {
        self.tracks.iter().map(|s| s.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Route a single-channel capture to the selected virtual bus.
    /// Never silently fold two buses together.
    pub fn route(&mut self, target: Channel) -> Result<(), &'static str> {
        if self.tracks.iter().all(|s| !s.is_empty()) {
            return Err("route requires a single-channel recording");
        }
        if self.tracks[target as usize].is_empty() {
            self.tracks.swap(0, 1);
            self.rates.swap(0, 1)
        }
        Ok(())
    }
    pub fn playback(&self, bus: Channel, origin: u64) -> Playback {
        Playback {
            samples: Arc::clone(&self.tracks[bus as usize]),
            origin,
            cursor: 0,
        }
    }
}

/// Independent cursor for a single wire. A checkpoint shares only the
/// immutable samples. It can be resumed without reopening the input.
#[derive(Default, Clone)]
pub struct Playback {
    samples: Arc<[Sample]>,
    origin: u64,
    cursor: usize,
}
impl Playback {
    pub fn total(&self) -> usize {
        self.samples.len()
    }
    pub fn released(&self) -> usize {
        self.cursor
    }
    pub fn deadline(&self) -> u64 {
        self.samples
            .get(self.cursor)
            .map_or(u64::MAX, |s| self.origin.saturating_add(s.tick))
    }
    pub(crate) fn pop_due(&mut self, at: u64) -> Option<Sample> {
        if self.deadline() > at {
            return None;
        }
        let s = self.samples.get(self.cursor).copied()?;
        self.cursor += 1;
        Some(s)
    }
}
