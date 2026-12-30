//! Portable command-line bench and desktop worker. The reusable
//! simulation loop lives in the library's Bench and Session types.
mod cli;
mod inputs;
mod load;
mod output;
mod scenario;
use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
