//! A small VLE interpreter. No platform addresses, device IDs, or firmware labels.
pub mod bus;
pub mod decode;
mod exceptions;
mod execute;
mod processor;
mod registers;
pub use bus::{Access, Bus, BusFault, FaultKind, Width};
pub use exceptions::{Exception, ExceptionEntry};
pub use processor::{Processor, StepError};
pub use registers::Registers;
