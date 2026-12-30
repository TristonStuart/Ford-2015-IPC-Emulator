//! Standalone client for a trusted local full_emulator worker.
//! No imports from the project. Copy this file and compile it with rustc.
//! See docs/performance.md for a bounded drive and two-build comparison.
use std::{
    env,
    error::Error,
    ffi::{OsStr, OsString},
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const USAGE: &str =
    "session_drive WORKER SECONDS [--compare OTHER_WORKER] [firmware and setup options]";

struct Worker {
    process: Child,
    header: String,
    pixels: Vec<u8>,
}
impl Worker {
    fn open(binary: &OsStr, args: &[OsString]) -> Result<Self> {
        let process = Command::new(binary)
            .arg("--session")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        Ok(Self {
            process,
            header: String::new(),
            pixels: Vec::new(),
        })
    }
    fn number(&self, key: &str) -> Result<u64> {
        let value = self
            .header
            .lines()
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .filter_map(|s| s.split_once('='))
            .find(|(name, _)| *name == key)
            .ok_or_else(|| format!("Missing reply field {key}"))?
            .1;
        Ok(value.parse()?)
    }
    // Each batch ends in exactly one run command. This client never
    // requests chip or CSV attachments. The pixel payload may be empty.
    fn exchange(&mut self, batch: &str) -> Result<()> {
        let input = self.process.stdin.as_mut().ok_or("Worker stdin closed")?;
        input.write_all(batch.as_bytes())?;
        input.flush()?;
        let output = self.process.stdout.as_mut().ok_or("Worker stdout closed")?;
        let mut prefix = [0; 4];
        output.read_exact(&mut prefix)?;
        let len = u64::from(u32::from_be_bytes(prefix));
        self.header.clear();
        if output.take(len).read_to_string(&mut self.header)? as u64 != len
            || !self.header.starts_with("IPC1 ")
        {
            return Err("Incomplete or invalid session header".into());
        }
        if let Some(fault) = self.header.lines().find_map(|s| s.strip_prefix('!')) {
            return Err(fault.to_owned().into());
        }
        let size = self.number("pixels")?;
        self.pixels.clear();
        if self
            .process
            .stdout
            .as_mut()
            .ok_or("Worker stdout closed")?
            .take(size)
            .read_to_end(&mut self.pixels)? as u64
            != size
        {
            return Err("Truncated LCD reply".into());
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        writeln!(
            self.process.stdin.take().ok_or("Worker stdin closed")?,
            "quit"
        )?;
        let status = self.process.wait()?;
        if !status.success() {
            return Err(format!("Worker exited with {status}").into());
        }
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // An early error (including a comparison failure) can leave a
        // worker blocked on the pipe. Reap only this client's own child.
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

fn step(worker: &mut Worker, other: &mut Option<Worker>, command: &str) -> Result<()> {
    worker.exchange(command)?;
    if let Some(reference) = other {
        reference.exchange(command)?;
        let tick = worker.number("tick")?;
        if worker.header != reference.header {
            return Err(format!("First differing header or CAN rows at tick {tick}").into());
        }
        if worker.pixels != reference.pixels {
            return Err(format!("First differing LCD at tick {tick}").into());
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1).peekable();
    let path = args.next().ok_or(USAGE)?;
    let seconds = args
        .next()
        .and_then(|s| s.to_str()?.parse::<u32>().ok())
        .filter(|&n| n > 0)
        .ok_or(USAGE)?;
    let compare = if args.peek().is_some_and(|a| a == "--compare") {
        args.next();
        Some(args.next().ok_or(USAGE)?)
    } else {
        None
    };
    let options: Vec<_> = args.collect();
    let mut worker = Worker::open(&path, &options)?;
    let mut other = compare
        .map(|binary| Worker::open(&binary, &options))
        .transpose()?;

    let label = if options.is_empty() {
        step(&mut worker, &mut other, "run 40\n")?;
        "Synthetic LCD"
    } else {
        // [OBSERVER PERF-01] Reference vehicle workload, independent of
        // highlighted menu or firmware version. Keep setup outside timing.
        for batch in [
            "set ignition 1\nrun 3550\n",
            "tap ok\nset rpm 800\nset belt 1\nrun 2100\n",
            "tap right\ntap down\ntap down\nrun 2500\n",
            "set rpm 2250\nset speed 9656\nrun 3400\n",
        ] {
            step(&mut worker, &mut other, batch)?;
        }
        "Vehicle drive"
    };
    if worker.number("width")? == 0 || worker.number("height")? == 0 {
        return Err("No active LCD after setup. Inspect boot coverage separately.".into());
    }
    let initial = worker.number("tick")?;
    let ops = worker.number("ops")?;
    let scans = worker.number("scans")?;
    let start = Instant::now();
    for _ in 0..u64::from(seconds) * 20 {
        for batch in ["run 16\n", "run 17\n", "run 17\n"] {
            step(&mut worker, &mut other, batch)?;
        }
    }
    let wall = start.elapsed().as_secs_f64();
    let modeled = (worker.number("tick")? - initial) as f64 / 64_000_000.0;
    if worker.number("stops")? != 0
        || worker.number("resets")? != 0
        || worker.number("scans")? == scans
        || worker.number("width")? == 0
    {
        return Err(
            "Interrupted run or inactive LCD. Inspect the guest before measuring speed.".into(),
        );
    }
    println!(
        "{label}   {modeled:.6} modeled s   {} instructions   {} scans",
        worker.number("ops")? - ops,
        worker.number("scans")? - scans
    );
    worker.finish()?;
    if let Some(mut reference) = other {
        reference.finish()?;
        println!(
            "Matched setup and {} replies including all headers, CAN rows and LCD payloads",
            u64::from(seconds) * 60
        );
    } else {
        println!("{wall:.4} wall s   {:.3}x real time", modeled / wall);
    }
    Ok(())
}
