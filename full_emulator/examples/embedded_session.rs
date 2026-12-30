//! Drive the registered devices from an in-process Rust client.
use full_emulator::{
    Bench,
    session::{Session, Update},
    synthetic,
};
use images::Boot;
use ipc_core::{Coverage, Machine};

fn main() -> Result<(), String> {
    let cpu = Machine::new(&synthetic::pattern(), Boot::Reset, Coverage::Strict)
        .map_err(|err| format!("image: {err:?}"))?;
    let mut session = Session::new(Bench::new(cpu));
    for command in [
        "break scan",
        "run 40",
        "save",
        "run 20",
        "restore",
        "step 1",
    ] {
        match session.submit(command)? {
            Update::Pending => continue,
            Update::Quit => break,
            Update::Reply(packet) => {
                if let Some(error) = packet.failure() {
                    return Err(error.into());
                }
                let tick = packet.fields().find(|(key, _)| *key == "tick").unwrap().1;
                let (width, height) = packet.display.map_or((0, 0), |f| (f.width, f.height));
                println!(
                    "{command}   tick {tick}   {width}x{height}   {} frames",
                    packet.traffic.len()
                );
            }
        }
    }
    assert_eq!(session.bench().machine.scans(), 1);
    Ok(())
}
