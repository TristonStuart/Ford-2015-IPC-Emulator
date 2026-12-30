//! Desktop-independent composition of board, vehicle and observers.
mod bench;
mod pacing;
pub mod synthetic;
pub use bench::{Bench, Progress};
pub use pacing::Pacing;
