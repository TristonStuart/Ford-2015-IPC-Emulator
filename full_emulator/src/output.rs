//! Explicit local exports. Never overwrite prior evidence or input files.
use display::Framebuffer;
use full_emulator::Bench;
use ipc_core::CYCLES_PER_MS;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

/// Only fixed emulator labels and numeric fields are serialized.
pub fn event_report(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut out = io::BufWriter::new(private_output(path)?);
    writeln!(
        out,
        "sequence,event_tick,observation_tick,pc,retired,kind,reason,value,instruction_pc"
    )?;
    if let Some(log) = bench.event_history() {
        for row in log.rows() {
            let pos = row.boundary;
            let e = &row.event;
            write!(
                out,
                "{},{},{},{:#010x},{},{},{},",
                row.sequence, row.tick, pos.tick, pos.pc, pos.retired, e.kind, e.reason
            )?;
            if let Some(v) = e.value {
                write!(out, "{v}")?
            }
            write!(out, ",")?;
            if let Some(pc) = e.instruction {
                write!(out, "{pc:#010x}")?
            }
            writeln!(out)?;
        }
    }
    out.flush()
}

pub fn report(bench: &Bench) {
    if let Some(log) = bench.event_history() {
        println!(
            "Events {} retained   {} previous observations dropped",
            log.rows().len(),
            log.dropped()
        );
        for row in log.rows() {
            let pos = row.boundary;
            let e = &row.event;
            println!(
                "Event  {:>5}   {:>12}   PC {:#010x}   {} {}{}{}",
                row.sequence,
                row.tick,
                pos.pc,
                e.kind,
                e.reason,
                e.value.map_or(String::new(), |v| format!("   {v:#x}")),
                e.instruction
                    .map_or(String::new(), |pc| format!("   instruction {pc:#010x}"))
            );
        }
    }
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
    let q = p.quadspi_activity();
    if let Some(opcode) = q.last_opcode {
        println!(
            "QSPI   {:02x} last   {} commands   {} completed   {} bytes   {} buffered   {} pending   {} CPU pops   {} DMA pops   {} overflows   {} interrupted",
            opcode,
            q.commands,
            q.completed,
            q.received,
            q.buffered,
            q.pending,
            q.drained,
            q.dma_drained,
            q.overflows,
            q.interrupted
        );
    }
    let nor = p.graphics_device();
    let stats = nor.activity();
    if stats != Default::default()
        || nor.status() != 0
        || q.tx_buffered != 0
        || q.underruns != 0
        || q.busy_reads != 0
        || q.rejected_tx_words != 0
    {
        println!(
            "NOR    {}   status {:#04x}   {} programs   {} erases   {} ignored   {} changed bytes",
            nor.phase().name(),
            nor.status(),
            stats.programs,
            stats.erases,
            stats.ignored,
            stats.changed_bytes
        );
        println!(
            "QSPI   {} TX bytes buffered   {} underruns   {} rejected words   {} reads during pulse",
            q.tx_buffered, q.underruns, q.rejected_tx_words, q.busy_reads
        );
    }
    let gfx = p.graphics_activity();
    if gfx.bursts != 0 || gfx.cpu.waits != 0 || gfx.dma.waits != 0 {
        println!(
            "AHB    {} graphics bursts   {} complete   {} replaced   {} words   {} hits",
            gfx.bursts, gfx.completed, gfx.replaced, gfx.words, gfx.hits
        );
        for (name, port) in [("CPU", gfx.cpu), ("DMA", gfx.dma)] {
            println!(
                "AHB    {name}   {} reads   {} waits   {} held reference ticks",
                port.reads, port.waits, port.ticks
            );
        }
    }
    if let Some(lights) = m.board().lighting() {
        for (side, face) in lights.faces.into_iter().enumerate() {
            println!(
                "LED    I2C1 {:#04x}   group {}   RGB {:?}   white {}   [LED-04]",
                0x60 + side,
                lights.group[side],
                face.rgb,
                face.white
            )
        }
    }
    if let Some(tick) = m.last_standby() {
        println!(
            "Power  {} standby entries   last at tick {tick}   WKPU {:#08x}",
            m.standby_entries(),
            p.wake_flags()
        );
    }
    if let Some((tick, flags)) = m.last_wake() {
        println!("Wake   tick {tick}   WKPU {flags:#08x}");
    }
    use ipc_core::FlashBank::{Code0, Code1, Data};
    for (bank, label) in [(Data, "DFLASH"), (Code0, "CFLASH0"), (Code1, "CFLASH1")] {
        let data = p.flash_activity(bank);
        if data == Default::default() && p.flash_phase(bank) == ipc_core::FlashPhase::Idle {
            continue;
        }
        println!(
            "{label} {:?}   {} programs   {} erased sectors   {} protected   {} failures   {} interruptions",
            p.flash_phase(bank),
            data.programs,
            data.erased_sectors,
            data.protected,
            data.failures,
            data.interrupted
        );
        println!(
            "Array  {} suspends   {} waits   {} read errors   {} indeterminate reads",
            data.suspends, data.waits, data.blocked_reads, data.indeterminate_reads
        );
    }
    if m.bus_wait_ticks() > 0 || m.waiting_for_bus() {
        println!(
            "Bus    {} stalled CPU ticks   held {}",
            m.bus_wait_ticks(),
            m.waiting_for_bus()
        );
    }
    if let Some(c) = m.cycle_counts() {
        println!(
            "Cycles {} total   {} core   {} flash waits   {} bridge waits",
            c.total(),
            c.issue,
            c.flash_wait,
            c.bridge_wait
        );
        println!(
            "Counts {} address stalls   {} splits   {} flash hits   {} flash misses",
            c.dependencies, c.splits, c.flash_hits, c.flash_misses
        );
    }
    if p.invalid_pwm_reloads() != 0 {
        println!(
            "PWM    [EMIOS-06] {} invalid active periods. Affected counters stopped.",
            p.invalid_pwm_reloads()
        )
    }
    if let Some(t) = p.raster() {
        println!(
            "Raster {} Hz / {}   {} clocks x {} lines   {:.4} Hz",
            t.source_hz,
            t.divisor,
            t.line_pixels,
            t.lines,
            t.refresh_hz()
        );
    }
    for channel in ipc_core::Channel::ALL {
        let bus = p.can_stats(channel);
        println!(
            "CAN{}   {} bit/s   wire {}   {} RX   {} TX   {} overruns   {} rate mismatches",
            channel as u8,
            bus.rate,
            bus.wire_rate,
            bus.received,
            bus.transmitted,
            bus.overruns,
            bus.timing_errors
        );
        if bus.logged != 0 {
            println!(
                "CAN{}   {} of {} recorded frames released",
                channel as u8, bus.released, bus.logged
            )
        }
        if bus.ack_errors != 0 || !bus.peer_ack {
            println!(
                "CAN{}   peer ACK {}   {} missing ACK slots   TEC {}",
                channel as u8,
                if bus.peer_ack {
                    "present"
                } else {
                    "suppressed"
                },
                bus.ack_errors,
                bus.tx_error_count
            )
        }
        if bus.tx_fault || bus.history.bit_errors != 0 || bus.bus_off {
            println!(
                "CAN{}   TX fault {}   {} bit errors   bus-off {}   {} entries   {} recoveries   {} soft resets while off   {} MCU resets while off   {} idle groups   ECR {}/{}",
                channel as u8,
                bus.tx_fault,
                bus.history.bit_errors,
                bus.bus_off,
                bus.history.entries,
                bus.history.recovered,
                bus.history.soft_resets,
                bus.history.mcu_resets,
                bus.recovery_sequences,
                bus.tx_error_count,
                bus.rx_error_count
            )
        }
        if bus.fifo_overflows != 0 {
            println!(
                "CAN{}   {} receive FIFO overflows",
                channel as u8, bus.fifo_overflows
            )
        }
    }
    for i in 0..4 {
        if let Some(s) = p.i2c_activity(i)
            && let Some(address) = s.last_address
        {
            println!(
                "I2C{i}   {address:#04x}   {} starts   {} stops   {} bytes   {} NACK",
                s.starts, s.stops, s.bytes, s.nacks
            );
        }
    }
    if p.motors().iter().any(|m| m.updates != 0) {
        let motors = p.motors();
        println!(
            "SMC    Tach {}   speed {}   coolant {}   fuel {}   phase steps",
            motors[3].position, motors[0].position, motors[2].position, motors[1].position
        );
    }
    let s = p.sound_signal(m.cycles());
    if s.mode != 0 || s.edges != 0 || s.completions != 0 {
        let pads = (0..133)
            .filter(|&pad| p.sound_pin(pad).is_some())
            .collect::<Vec<_>>();
        println!(
            "SGL    {:#010x}   {} digital edges   {} high ticks   pads {pads:?}",
            s.mode, s.edges, s.high_ticks
        );
    }
    if p.system_hz() > 64_000_000 {
        println!("Warning: nominal clock exceeds the profile's 64 MHz range. Timing unverified.")
    }
    if let Some(c) = m.last_checkstop() {
        println!(
            "CPU    {} checkstops   last {:?} {:#010x}, PC {:#010x}, MSR {:#010x}, tick {}",
            m.checkstops(),
            c.fault.access,
            c.fault.address,
            c.pc,
            c.msr,
            c.tick
        );
    }
    if let Some(x) = m.last_exception() {
        println!(
            "CPU    {} exceptions   last {:?} at {:#010x} to {:#010x}",
            m.exceptions(),
            x.kind,
            x.pc,
            x.vector
        );
    }
    if let Some((cycles, cause)) = m.last_reset() {
        println!("Reset  {cause:?} at reference tick {cycles} (most recent)");
    }
    if let Some(log) = &bench.regions {
        for (name, row) in full_emulator::regions::NAMES.iter().zip(log.rows()) {
            print!(
                "Region {name:11} {} attempts   {} retired   {} entries",
                row.attempts, row.retired, row.entries
            );
            if let (Some((t, start)), Some((at, last))) = (row.first, row.last) {
                print!("   first {start:#010x} at {t}   last {last:#010x} at {at}");
            }
            println!();
        }
        println!(
            "Reads  {} internal data flash   {} external DATA   CPU and DMA accesses",
            m.board().data_flash_reads(),
            m.board().graphics_reads()
        );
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
    if !p.assumed_writes.is_empty() {
        let hits = p.assumed_writes.values().map(|h| h.writes).sum::<u64>();
        println!(
            "Map    [MAP-01] {hits} writes acknowledged without storage at {} absent register addresses",
            p.assumed_writes.len()
        );
    }
    if let Some((first, _)) = p.unmodeled.iter().min_by_key(|(_, h)| h.first_tick) {
        let hits = p
            .unmodeled
            .values()
            .map(|h| h.reads + h.writes)
            .sum::<u64>();
        println!(
            "MMIO   {} unmodeled addresses   {hits} accesses   first {first:#010x}  [REG-01]",
            p.unmodeled.len()
        );
    }
    if let Some((first, _)) = p.transfer_errors.iter().min_by_key(|(_, h)| h.first_tick) {
        let hits = p
            .transfer_errors
            .values()
            .map(|h| h.reads + h.writes)
            .sum::<u64>();
        println!(
            "Bus    Transfer errors {hits}   distinct addresses {}   first {first:#010x}  [BUS-01]",
            p.transfer_errors.len()
        );
        if p.coverage_mode() == ipc_core::Coverage::Compatibility {
            println!(
                "       [BUS-02] Compatibility discarded these writes and supplied zero on reads."
            );
        } else {
            println!("       The CPU models precise external termination for this device profile.");
        }
    }
}

pub fn mmio(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut f = BufWriter::new(private_output(path)?);
    writeln!(f, "address,reads,writes,kind,first_tick")?;
    let p = bench.machine.board().peripherals();
    for (kind, group) in [
        ("unmodeled", &p.unmodeled),
        ("assumed_write", &p.assumed_writes),
        ("transfer_error", &p.transfer_errors),
    ] {
        for (address, h) in group {
            writeln!(
                f,
                "{address:#010x},{},{},{kind},{}",
                h.reads, h.writes, h.first_tick
            )?;
        }
    }
    f.flush()
}

/// Snapshot only. No register read or trace callback into the guest.
pub fn lighting(bench: &Bench, path: &Path) -> io::Result<()> {
    let m = &bench.machine;
    let lights = m
        .board()
        .lighting()
        .ok_or_else(|| io::Error::other("no lighting pair attached"))?;
    let mut out = BufWriter::new(private_output(path)?);
    writeln!(
        out,
        "tick,bus,address,channel,mode,pwm,iref,group,drive_q16,white_q16"
    )?;
    for side in 0..2 {
        for (index, o) in lights.outputs[side].iter().enumerate() {
            writeln!(
                out,
                "{},1,{:#04x},{},{:?},{},{},{},{},{}",
                m.cycles(),
                0x60 + side,
                index,
                o.mode,
                o.pwm,
                o.gain,
                lights.group[side],
                o.drive,
                lights.faces[side].white
            )?
        }
    }
    out.flush()
}

pub fn pwm(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut f = BufWriter::new(private_output(path)?);
    let p = bench.machine.board().peripherals();
    let now = bench.machine.cycles();
    writeln!(
        f,
        "tick,module,channel,mode,source_hz,divisor,counter,active_a,active_b,pending_a,pending_b,periods,edges,level,status,pads,nominal_hz,nominal_high_pct"
    )?;
    for bank in 0..2 {
        for n in 0..24 {
            let Some(c) = p.emios_channel(bank, n, now) else {
                continue;
            };
            if !matches!(c.mode, 0x58 | 0x5a) {
                continue;
            }
            let pads = (0..133)
                .filter(|&pin| {
                    p.emios_pin(pin)
                        .is_some_and(|(b, k, _)| b == bank && k == n)
                })
                .map(|pin| pin.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            // Nominal steady-state waveform, before any mixer or pad.
            // A forced match or pending update may change actual pulse time.
            let frequency = f64::from(c.source_hz) / f64::from(c.divisor) / f64::from(c.b);
            let duty = f64::from(c.a.min(c.b)) / f64::from(c.b);
            let high = 100.0
                * if c.control & 0x80 == 0 {
                    duty
                } else {
                    1.0 - duty
                };
            writeln!(
                f,
                "{now},{bank},{n},{:#04x},{},{},{},{},{},{},{},{},{},{},{:#010x},{pads},{frequency:.3},{high:.3}",
                c.mode,
                c.source_hz,
                c.divisor,
                c.counter,
                c.a,
                c.b,
                c.pending_a,
                c.pending_b,
                c.periods,
                c.edges,
                u8::from(c.high),
                c.status
            )?;
        }
    }
    f.flush()
}

pub fn screen(frame: &Framebuffer, path: &Path) -> io::Result<()> {
    let mut f = BufWriter::new(private_output(path)?);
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

/// Create output without replacing any prior file. Keep captures private
/// by default on systems that provide POSIX permission bits.
pub fn private_output(path: &Path) -> io::Result<File> {
    let mut opts = File::options();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}
pub fn can(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(private_output(path)?);
    ipc_core::write_can_csv(&mut out, bench.traffic.as_deref().unwrap_or_default(), true)?;
    out.flush()
}

/// Human-readable state after an explicit debugger request.
pub fn debug(bench: &Bench) {
    for pos in bench.debug.history() {
        println!(
            "Recent tick {:>12}   retired {:>12}   PC {:#010x}",
            pos.tick, pos.retired, pos.pc
        );
    }
    if let Some(hit) = bench.debug.hit() {
        println!(
            "Break  {}   PC {:#010x}   tick {}   retired {}",
            hit.target, hit.position.pc, hit.position.tick, hit.position.retired
        )
    }
    let r = bench.machine.regs();
    println!(
        "State  LR {:08x}   CTR {:08x}   MSR {:08x}   CR {:08x}   XER {:08x}",
        r.lr, r.ctr, r.msr, r.cr, r.xer
    );
    let id = bench.machine.identity();
    let hex = |v: Option<u32>| v.map_or_else(|| "unknown".to_owned(), |x| format!("{x:08x}"));
    println!(
        "Core   PIR {:02x}   PVR {}   SVR {}   PID {:02x}",
        id.core,
        hex(id.processor_version),
        hex(id.system_version),
        r.pid
    );
    println!(
        "SPR    SPRG0 {:08x}   SPRG1 {:08x}   DSRR0 {:08x}   DSRR1 {:08x}",
        r.sprg0, r.sprg1, r.dsrr0, r.dsrr1
    );
    println!(
        "Impl   HID0 {:08x}   HID1 {:08x}   BUCSR {:08x}",
        r.hid0, r.hid1, r.bucsr
    );
    for i in (0..32).step_by(4) {
        print!("GPR   ");
        for (j, value) in r.gpr.iter().enumerate().skip(i).take(4) {
            print!(" r{j:02} {value:08x}  ")
        }
        println!();
    }
}

/// Write a new local artifact. Never reopen an existing path for a
/// snapshot, even if it is a different spelling of an input path.
pub fn save_chip(bench: &Bench, format: images::Encoding, path: &Path) -> io::Result<()> {
    let data = bench.machine.board().eeprom().snapshot(format);
    let mut output = private_output(path)?;
    output.write_all(&data)?;
    output.sync_all()
}
pub fn save_data(bench: &Bench, path: &Path) -> io::Result<()> {
    let p = bench.machine.board().peripherals();
    let mut out = private_output(path)?;
    out.write_all(p.data_flash())?;
    out.sync_all()?;
    println!(
        "DFLASH Saved committed user array at tick {}   controller {:?}",
        bench.machine.cycles(),
        p.data_flash_phase()
    );
    Ok(())
}
pub fn eeprom_report(bench: &Bench, path: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(private_output(path)?);
    writeln!(out, "tick,operation,phase,word_index,changed_words")?;
    for event in bench
        .machine
        .board()
        .eeprom()
        .transactions()
        .unwrap_or_default()
    {
        write!(
            out,
            "{},{:?},{:?},",
            event.tick, event.operation, event.phase
        )?;
        if let Some(n) = event.word {
            write!(out, "{n}")?
        }
        writeln!(out, ",{}", event.changed)?;
    }
    out.flush()
}
