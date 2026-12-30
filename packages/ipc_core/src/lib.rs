//! Headless virtual FR33. One virtual clock. No desktop or firmware labels.
pub mod fr33;
mod machine;
pub use machine::{Event, Machine};
pub use mpc5606s::{Coverage, ResetCause};
pub const CYCLES_PER_MS: u64 = 64000;
pub use e200::StepError as ExecutionError;
