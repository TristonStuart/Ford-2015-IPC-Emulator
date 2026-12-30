//! Desktop-independent composition of board, vehicle and observers.
mod bench;
mod pacing;
pub mod regions;
pub mod synthetic;
pub use bench::{Bench, ClockObservation, Progress};
pub use pacing::Pacing;

pub mod session;
