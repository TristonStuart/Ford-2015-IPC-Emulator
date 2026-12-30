//! Headless virtual FR33. One virtual clock. No desktop or firmware labels.
pub mod fr33;
mod machine;
mod timing;
pub use machine::{Checkstop, Event, Machine};
pub use mpc5606s::{BusOffHistory, ClockConfig, ClockPhase, Coverage, REFERENCE_HZ, ResetCause};
pub use mpc5606s::{DataFlashActivity, DataFlashPhase, FlashActivity, FlashBank, FlashPhase};
pub use timing::{CycleCounts, Timing};
/// Reference time, independent of CPU frequency.
pub const CYCLES_PER_MS: u64 = REFERENCE_HZ / 1000;
pub use e200::{Exception, ExceptionEntry, Identity, StepError as ExecutionError, Width};

pub use can::{
    Channel, Frame, Node, Outcome, Recording, Sender, Traffic, recording::HEADER as CAN_HEADER,
};

pub use can::recording::write_csv as write_can_csv;
