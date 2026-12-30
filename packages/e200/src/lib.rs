//! A small VLE interpreter. No platform addresses, device IDs, or firmware labels.
mod alu;
pub mod bus;
mod cache;
pub use cache::DecodeCache;
pub mod decode;
mod exceptions;
mod execute;
mod processor;
mod spr;
pub use spr::Identity;
mod registers;
pub mod timing;
mod transfer;
pub use bus::{Access, Bus, BusFault, FaultKind, Width};
pub use exceptions::{Exception, ExceptionEntry};
pub use processor::{Processor, StepError};
pub use registers::Registers;
