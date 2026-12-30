//! Explicit local exports. Never overwrite prior evidence or input files.
use display::Framebuffer;
use full_emulator::Bench;
use ipc_core::CYCLES_PER_MS;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

pub fn report(bench: &Bench) {
    let m = &bench.machine;
    let chip = m.board().eeprom();
    let p = m.board().peripherals();
    println!(
        "CPU    PC {:#010x}   {} instructions   {:.3} ms modeled",
        m.regs().pc,
        m.retired(),
        m.cycles() as f64 / CYCLES_PER_MS as f64
    );
    println!(
        "Board  {} interrupts   {} DMA   {} resets   {} CAN RX   {} CAN TX",
        m.interrupts(),
        p.dma_count,
        m.resets(),
        m.received(),
        bench.sent
    );
    println!(
        "Chip   {} reads   {} writes   {} erases   busy {}",
        chip.counts.reads,
        chip.counts.writes,
        chip.counts.erases,
        chip.busy_until().is_some()
    );
    println!(
        "Clock  {} Hz, {:?}, {} completed mode transitions",
        p.system_hz(),
        p.clock_phase(),
        p.mode_transitions()
    );
    if p.system_hz() > 64_000_000 {
        println!("Warning: nominal clock exceeds the profile's 64 MHz range. Timing unverified.")
    }
    if let Some((cycles, cause)) = m.last_reset() {
        println!("Reset  {cause:?} at reference tick {cycles} (most recent)");
    }
    if let Some(trace) = &bench.trace {
        for v in &trace.visits {
            println!("Visit  {:>10}   {:#010x}   {}", v.instruction, v.pc, v.name)
        }
    }
    match &bench.display {
        Some(f) => println!(
            "LCD    {}x{}   scan {}   {} layers   {} skipped   {} foreground pixels",
            f.width,
            f.height,
            m.scans(),
            f.layers,
            f.skipped,
            f.non_background
        ),
        None => println!("LCD    No active scanout"),
    }
    let fallback = p
        .unmodeled
        .values()
        .map(|h| h.reads + h.writes)
        .sum::<u64>();
    if fallback > 0 {
        println!(
            "MMIO   {} unmodeled addresses   {fallback} accesses   see --mmio-report",
            p.unmodeled.len()
        );
    }
}

pub fn mmio(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut f = BufWriter::new(File::create_new(path)?);
    writeln!(f, "address,reads,writes")?;
    for (address, hits) in &bench.machine.board().peripherals().unmodeled {
        writeln!(f, "{address:#010x},{},{}", hits.reads, hits.writes)?;
    }
    f.flush()
}

pub fn screen(frame: &Framebuffer, path: &Path) -> io::Result<()> {
    let mut f = BufWriter::new(File::create_new(path)?);
    // 24-bit BMP. Each scanout width is a multiple of 16 pixels.
    let len = (frame.width * frame.height * 3) as u32;
    let mut header = [0u8; 54];
    header[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, len + 54),
        (10, 54),
        (14, 40),
        (18, frame.width as u32),
        (22, frame.height as u32),
        (26, 0x00180001),
        (34, len),
    ] {
        header[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    f.write_all(&header)?;
    for row in frame.rgba.chunks_exact(frame.width * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            f.write_all(&[p[2], p[1], p[0]])?
        }
    }
    f.flush()
}
