//! Desktop-independent composition of board, vehicle and observers.
mod bench;
pub mod events;
mod pacing;
pub mod regions;
pub mod synthetic;
pub use bench::{Bench, ClockObservation, Progress};
pub use pacing::Pacing;

pub mod session;

/// Context for an unresolved device setting on either host.
pub fn execution_issue(error: ipc_core::ExecutionError) -> String {
    use ipc_core::ExecutionError::*;
    match error {
        MissingIdentity(n) => {
            let (name, flag) = if n == 287 {
                ("PVR", "--pvr")
            } else {
                ("SVR", "--svr")
            };
            format!(
                "Guest read {name} (SPR {n}). Supply a known value in the timing profile or with {flag}."
            )
        }
        UnsupportedRegister(n) => format!("Debug SPR {n} is unmodeled [SPR-01]"),
        other => format!("{other:?}"),
    }
}
