//! Standalone classic CAN frame representation and timed virtual links.
mod frame;
pub mod recording;
pub use recording::{Playback, Recording};
mod wire;
pub use frame::{Frame, FrameError};
pub use wire::{Acknowledgement, Channel, Node, Outcome, Sender, Traffic, Transmission, Wire};
