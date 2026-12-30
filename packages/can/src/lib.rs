//! Standalone classic CAN frame representation and timed virtual links.
mod frame;
mod wire;
pub use frame::{Frame, FrameError};
pub use wire::{Channel, Node, Outcome, Sender, Traffic, Transmission, Wire};
