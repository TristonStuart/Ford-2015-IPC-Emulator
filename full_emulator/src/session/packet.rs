use super::{Runtime, Snapshot};
use ipc_core::{Channel, FlashBank, Sender};
use std::io::{self, Write};

fn mycolor_fields(header: &mut Vec<u8>, request: vehicle::mycolor::MyColor) -> io::Result<()> {
    use vehicle::mycolor::Choice;
    write!(
        header,
        " colorTick={} ambientLow={}",
        request.tick,
        u8::from(request.low)
    )?;
    for (prefix, choice) in [("ambient", request.ambient), ("gauge", request.gauge)] {
        let code = match choice {
            Choice::Off => 0,
            Choice::Preset(n) => n,
            Choice::Custom([r, g, b]) => {
                write!(header, " {prefix}R={r} {prefix}G={g} {prefix}B={b}")?;
                8
            }
            Choice::Unknown => 255,
        };
        write!(header, " {prefix}Color={code}")?;
    }
    Ok(())
}

impl Runtime {
    pub(super) fn packet(
        &mut self,
        last_scan: &mut Option<u64>,
        saved: bool,
        chip_request: Option<Snapshot>,
        csv: bool,
        devices: bool,
        mycolor: bool,
    ) -> io::Result<Reply<'_>> {
        let m = &self.bench.machine;
        let board = m.board();
        let p = board.peripherals();
        let indicators = board.indicators();
        let motors = p.motors();
        let chip = board.eeprom().counts;
        let mut header = Vec::with_capacity(1024);
        let (width, height, pixels) = if let Some(lcd) = &self.bench.display {
            let changed = *last_scan != Some(m.scans());
            *last_scan = Some(m.scans());
            (
                lcd.width,
                lcd.height,
                if changed {
                    lcd.rgba.as_slice()
                } else {
                    &[][..]
                },
            )
        } else {
            *last_scan = None;
            (0, 0, &[][..])
        };
        let r = m.regs();
        let refresh = p
            .raster()
            .map_or(0, |t| (t.refresh_hz() * 1000.0).round() as u64);
        write!(
            header,
            "IPC1 tick={} ops={} pc={} msr={} lr={} sp={} hz={} phase={:?} scans={} panelMilliHz={refresh} width={width} height={height} pixels={} saved={}",
            m.cycles(),
            m.retired(),
            r.pc,
            r.msr,
            r.lr,
            r.gpr[1],
            p.system_hz(),
            p.clock_phase(),
            m.scans(),
            pixels.len(),
            u8::from(saved)
        )?;
        if devices {
            super::devices::append(&mut header, board)?;
        }
        let mut report = Vec::new();
        if csv {
            let events = self.bench.traffic.as_deref().unwrap_or_default();
            ipc_core::write_can_csv(&mut report, events, true)?;
            write!(
                header,
                " csvBytes={} csvRows={}",
                report.len(),
                events.len()
            )?;
        }
        let eeprom = board.eeprom();
        write!(
            header,
            " chipDue={} chipCycleUs={}",
            eeprom.busy_until().unwrap_or(0),
            eeprom.cycle_us()
        )?;
        if let Some(request) = chip_request {
            match request {
                Snapshot::Eeprom(format) => write!(
                    header,
                    " chipBytes={} chipFormat={format:?}",
                    images::CHIP_SIZE
                )?,
                Snapshot::DataFlash => write!(
                    header,
                    " chipBytes={} chipFormat=DataFlash",
                    images::DATA_FLASH_SIZE
                )?,
            }
        }
        for (bank, key) in [
            (FlashBank::Data, "dflash"),
            (FlashBank::Code0, "cflash0"),
            (FlashBank::Code1, "cflash1"),
        ] {
            let flash = p.flash_activity(bank);
            let due = if p.modifying_bank() == Some(bank) {
                p.flash_due().unwrap_or(0)
            } else {
                0
            };
            write!(
                header,
                " {key}Phase={:?} {key}Due={due} {key}Programs={} {key}Erases={} {key}Protected={} {key}Failures={} {key}Interrupted={} {key}Suspends={} {key}Waits={} {key}Blocked={} {key}Unknown={}",
                p.flash_phase(bank),
                flash.programs,
                flash.erased_sectors,
                flash.protected,
                flash.failures,
                flash.interrupted,
                flash.suspends,
                flash.waits,
                flash.blocked_reads,
                flash.indeterminate_reads,
            )?;
            if let Some(at) = flash.last_change {
                write!(header, " {key}Changed={at}")?
            }
        }
        write!(
            header,
            " busWaitTicks={} busHeld={}",
            m.bus_wait_ticks(),
            u8::from(m.waiting_for_bus())
        )?;
        write!(
            header,
            " busClockStopped={}",
            u8::from(m.waiting_for_clock())
        )?;
        let gfx = p.graphics_activity();
        write!(
            header,
            " gfxBursts={} gfxDone={} gfxReplaced={} gfxWords={} gfxHits={} gfxPending={} gfxReady={}",
            gfx.bursts,
            gfx.completed,
            gfx.replaced,
            gfx.words,
            gfx.hits,
            gfx.pending,
            gfx.available
        )?;
        for (name, port) in [("Cpu", gfx.cpu), ("Dma", gfx.dma)] {
            write!(
                header,
                " gfx{name}Reads={} gfx{name}Waits={} gfx{name}Ticks={}",
                port.reads, port.waits, port.ticks
            )?;
        }
        let q = p.quadspi_activity();
        let nor = p.graphics_device();
        let chip_stats = nor.activity();
        write!(
            header,
            " norPhase={} norStatus={} norDue={} norPrograms={} norErases={} norIgnored={} norChanges={} qspiTxBytes={} qspiUnderruns={} qspiRejected={} qspiBusyReads={}",
            nor.phase().name(),
            nor.status(),
            nor.deadline().unwrap_or(0),
            chip_stats.programs,
            chip_stats.erases,
            chip_stats.ignored,
            chip_stats.changed_bytes,
            q.tx_buffered,
            q.underruns,
            q.rejected_tx_words,
            q.busy_reads
        )?;
        if let Some(tick) = chip_stats.last_change {
            write!(header, " norChanged={tick}")?
        }
        write!(
            header,
            " qspiCommands={} qspiDone={} qspiBytes={} qspiBuffered={} qspiPending={} qspiCpu={} qspiDma={} qspiOverflow={} qspiInterrupted={}",
            q.commands,
            q.completed,
            q.received,
            q.buffered,
            q.pending,
            q.drained,
            q.dma_drained,
            q.overflows,
            q.interrupted
        )?;
        if let Some(opcode) = q.last_opcode {
            write!(header, " qspiOpcode={opcode}")?
        }
        for (i, mask) in p.peripheral_masks().into_iter().enumerate() {
            write!(header, " ps{i}={mask}")?
        }
        write!(
            header,
            " region={} dflashReads={} graphicsReads={}",
            crate::regions::label(r.pc),
            board.data_flash_reads(),
            board.graphics_reads()
        )?;
        if let Some(boot) = self.bench.boot_status() {
            write!(
                header,
                " bootTicks={} appExecuted={} lcdPopulated={} workerVersion={}",
                boot.since_reset,
                u8::from(boot.application_executed),
                u8::from(boot.populated),
                env!("CARGO_PKG_VERSION")
            )?;
            if let Some(error) = self.failure {
                use ipc_core::ExecutionError::*;
                match error {
                    Bus(fault) | Checkstop(fault) => write!(
                        header,
                        " faultKind={:?} faultAddress={}",
                        fault.kind, fault.address
                    )?,
                    UnknownInstruction { .. } => write!(header, " faultKind=Instruction")?,
                    MissingIdentity(_) => write!(header, " faultKind=Identity")?,
                    UnsupportedRegister(_) => write!(header, " faultKind=Register")?,
                    UndefinedDivision => write!(header, " faultKind=Division")?,
                }
            }
        }
        if let Some(regions) = &self.bench.regions {
            for (i, row) in regions.rows().iter().enumerate() {
                write!(
                    header,
                    " attempts{i}={} retired{i}={} entries{i}={}",
                    row.attempts, row.retired, row.entries
                )?;
            }
        }
        write!(header, " timing={}", m.timing().name())?;
        if let Some(c) = m.cycle_counts() {
            write!(
                header,
                " issue={} stalls={} splits={} flashWait={} bridgeWait={} flashHits={} flashMisses={}",
                c.issue,
                c.dependencies,
                c.splits,
                c.flash_wait,
                c.bridge_wait,
                c.flash_hits,
                c.flash_misses
            )?;
        }
        write!(
            header,
            " logExcluded={} simVehicle={} simCAN={}",
            self.bench.excluded_ipc,
            u8::from(self.bench.vehicle.is_some()),
            u8::from(self.bench.generated_can && self.bench.vehicle.is_some())
        )?;
        if let Some(car) = &self.bench.vehicle {
            write!(
                header,
                " road={} rpm={} ground={} groundAuto={} speedStatus={} pedalStatus={} pedal={} lat={} lon={}",
                car.speed_centi_kph,
                car.rpm,
                car.ground_speed(),
                u8::from(car.abs.ground_speed.is_none()),
                u8::from(car.abs.speed_status),
                u8::from(car.abs.pedal_status),
                u8::from(car.pedal),
                car.lateral_centi_g,
                car.longitudinal_centi_g
            )?;
            let ramp = car.ramp();
            let target = ramp.map(|r| r.target());
            write!(
                header,
                " rampLeft={} rampMs={} rampTo={} rampRpm={} rampBrake={}",
                ramp.map_or(0, |r| r.remaining_ms(m.cycles() / ipc_core::CYCLES_PER_MS)),
                target.map_or(0, |t| t.duration_ms.get()),
                target.map_or(0, |t| t.speed_centi_kph),
                target.map_or(0, |t| t.rpm),
                u8::from(target.is_some_and(|t| t.brake))
            )?;
            let t = car.temperatures();
            write!(
                header,
                " headC={} oilC={} transC={} boost={} oilLow={} idleStatus={}",
                t.cylinder_head_c,
                t.engine_oil_c,
                t.transmission_c,
                car.gauges.manifold_deci_kpa,
                u8::from(car.gauges.oil_pressure_low),
                car.gauges.idle as u8
            )?;

            write!(
                header,
                " dimmer={} panelRequest={}",
                car.panel.code(car.parking, car.dimmer),
                car.dimmer_request()
            )?;
            write!(
                header,
                " quietAfter={} busQuiet={}",
                car.quiet_after_ms.map_or(-1, i64::from),
                u8::from(car.bus_quiet(m.cycles() / ipc_core::CYCLES_PER_MS))
            )?;
        }
        write!(
            header,
            " standby={} sleeps={} wkpu={}",
            u8::from(m.in_standby()),
            m.standby_entries(),
            p.wake_flags()
        )?;
        if let Some(tick) = m.last_standby() {
            write!(header, " sleepTick={tick}")?
        }
        if let Some((tick, flags)) = m.last_wake() {
            write!(header, " wakeTick={tick} wakeFlags={flags}")?
        }
        write!(header, " invalidPWM={}", p.invalid_pwm_reloads())?;
        if mycolor {
            if let Some(code) = self.bench.panel_code {
                write!(header, " panelCode={code}")?;
            }
            if let Some(car) = &self.bench.vehicle {
                write!(
                    header,
                    " panelMode={:?} dayLevel={} nightLevel={}",
                    car.panel.mode, car.panel.day, car.panel.night
                )?;
            }
        }
        if mycolor && let Some(request) = self.bench.mycolor {
            mycolor_fields(&mut header, request)?;
        }
        if let Some(lights) = board.lighting() {
            for (side, face) in lights.faces.into_iter().enumerate() {
                let [red, green, blue] = face.rgb;
                write!(
                    header,
                    " ledGroup{side}={} red{side}={red} green{side}={green} blue{side}={blue} white{side}={}",
                    lights.group[side], face.white
                )?;
            }
        }
        if let Some(log) = self.bench.event_history() {
            write!(
                header,
                " eventDepth={} eventTotal={} eventDropped={} eventLog=",
                log.limit(),
                log.total(),
                log.dropped()
            )?;
            for (i, row) in log.rows().enumerate() {
                if i > 0 {
                    write!(header, ",")?
                }
                let p = row.boundary;
                let e = &row.event;
                write!(
                    header,
                    "{}@{}@{}@{}@{}@{}@{}@",
                    row.sequence, row.tick, p.tick, p.pc, p.retired, e.kind, e.reason
                )?;
                if let Some(value) = e.value {
                    write!(header, "{value}")?
                } else {
                    write!(header, "-")?
                }
                write!(header, "@")?;
                if let Some(pc) = e.instruction {
                    write!(header, "{pc}")?
                } else {
                    write!(header, "-")?
                }
            }
        }
        let debug = &self.bench.debug;
        if let Some(t) = debug.target() {
            write!(header, " armed={t}")?
        }
        if let Some(hit) = debug.hit() {
            write!(header, " stopped={}", hit.target)?
        }
        write!(
            header,
            " history={} ctr={} cr={} xer={} ivpr={} srr0={} srr1={} csrr0={} csrr1={} dear={} esr={} mcsr={}",
            debug.depth(),
            r.ctr,
            r.cr,
            r.xer,
            r.ivpr,
            r.srr0,
            r.srr1,
            r.csrr0,
            r.csrr1,
            r.dear,
            r.esr,
            r.mcsr
        )?;
        let id = m.identity();
        write!(
            header,
            " sprg0={} sprg1={} pid={} pir={} hid0={} hid1={} bucsr={} dsrr0={} dsrr1={}",
            r.sprg0, r.sprg1, r.pid, id.core, r.hid0, r.hid1, r.bucsr, r.dsrr0, r.dsrr1
        )?;
        if let Some(pvr) = id.processor_version {
            write!(header, " pvr={pvr}")?
        }
        if let Some(svr) = id.system_version {
            write!(header, " svr={svr}")?
        }
        for (i, v) in r.gpr.iter().enumerate() {
            write!(header, " r{i}={v}")?
        }
        if !debug.history().is_empty() {
            write!(header, " recent=")?;
            for (i, p) in debug.history().iter().enumerate() {
                if i != 0 {
                    write!(header, ",")?
                }
                write!(header, "{:08X}@{}@{}", p.pc, p.tick, p.retired)?;
            }
        }
        write!(
            header,
            " resets={} stops={} exceptions={} irq={} dma={} unknown={} disputed={} reads={} writes={} lamps={}",
            m.resets(),
            m.checkstops(),
            m.exceptions(),
            m.interrupts(),
            p.dma_count,
            p.unmodeled.len(),
            p.transfer_errors.len(),
            chip.reads,
            chip.writes,
            indicators.lamps
        )?;
        if let Some(i2c) = p.i2c_activity(1) {
            write!(header, " nacks={} i2cBytes={}", i2c.nacks, i2c.bytes)?;
        }
        if let Some(stopped) = m.last_checkstop() {
            write!(
                header,
                " stopPC={} stopAddress={}",
                stopped.pc, stopped.fault.address
            )?;
        }
        if let Some(entry) = m.last_exception() {
            write!(
                header,
                " exception={:?} exceptionPC={} exceptionVector={}",
                entry.kind, entry.pc, entry.vector
            )?;
            if let Some(fault) = entry.fault {
                write!(header, " exceptionAddress={}", fault.address)?
            }
        }
        if let Some((_, cause)) = m.last_reset() {
            write!(header, " reset={cause:?}")?;
        }
        for (i, value) in indicators.selector.iter().enumerate() {
            write!(header, " gear{i}={value}")?;
        }
        for (i, motor) in motors.iter().take(4).enumerate() {
            write!(
                header,
                " m{i}={} a{i}={} b{i}={} u{i}={}",
                motor.position, motor.coils[0], motor.coils[1], motor.updates
            )?;
        }
        for bus in Channel::ALL {
            let n = bus as u8;
            let s = p.can_stats(bus);
            let tec = s.tx_error_count;
            write!(header, " logged{n}={} released{n}={}", s.logged, s.released)?;
            write!(
                header,
                " ack{n}={} ackErr{n}={} tec{n}={tec} lost{n}={}",
                u8::from(s.peer_ack),
                s.ack_errors,
                s.fifo_overflows
            )?;
            write!(
                header,
                " txFault{n}={} bitErr{n}={} busOff{n}={} offCount{n}={} recoveries{n}={} idleGroups{n}={} rec{n}={}",
                u8::from(s.tx_fault),
                s.history.bit_errors,
                u8::from(s.bus_off),
                s.history.entries,
                s.history.recovered,
                s.recovery_sequences,
                s.rx_error_count
            )?;
            write!(
                header,
                " offResets{n}={} manualOff{n}={}",
                s.history.soft_resets,
                u8::from(s.manual_recovery)
            )?;
            write!(header, " offMcuResets{n}={}", s.history.mcu_resets)?;
            if let Some(tick) = s.history.last_entry {
                write!(header, " offTick{n}={tick}")?
            }
            if let Some(tick) = s.history.last_exit {
                write!(header, " offExit{n}={tick}")?
            }
            write!(
                header,
                " hz{n}={} wire{n}={} rx{n}={} tx{n}={} over{n}={} mismatch{n}={}",
                s.rate, s.wire_rate, s.received, s.transmitted, s.overruns, s.timing_errors
            )?;
        }
        if let Some(ft) = &self.bench.adapter {
            write!(
                header,
                " ft={} ftMiss={} ftHz={} ftBus={} ftPins={}",
                if ft.is_binary() { "DVI" } else { "ELM" },
                self.bench.rate_rejections,
                ft.rate(),
                ft.channel() as u8,
                if ft.uses_pins_3_11() { "3/11" } else { "6/14" }
            )?;
        }
        write!(header, " assumed={}", p.assumed_writes.len())?;
        let s = p.sound_signal(m.cycles());
        writeln!(
            header,
            " sound={} edges={} mode={:?}",
            u8::from(s.high),
            s.edges,
            p.coverage_mode()
        )?;
        if let Some(ft) = &mut self.bench.adapter {
            let bytes = ft.drain_output();
            if !bytes.is_empty() {
                write!(header, ":")?;
                for b in bytes {
                    write!(header, "{b:02X}")?;
                }
                writeln!(header)?;
            }
        }
        if let Some(error) = self.failure {
            writeln!(header, "!{}", crate::execution_issue(error))?;
        }
        let traffic = std::mem::take(self.bench.traffic.as_mut().expect("session traffic"));
        for e in &traffic {
            let tx = e.transfer;
            let frame = tx.frame;
            let who = match tx.sender {
                Sender::Controller(_) => "IPC",
                Sender::Adapter => "Adapter",
                Sender::Recorded => "Recorded",
                Sender::Vehicle => "Vehicle",
            };
            write!(
                header,
                "{} {} {} {:X} {} {} ",
                tx.end,
                e.channel as u8,
                who,
                frame.id(),
                if frame.is_extended() { "X" } else { "S" },
                frame.dlc()
            )?;
            if frame.is_remote() {
                write!(header, "RTR")?;
            } else if frame.data().is_empty() {
                write!(header, "-")?;
            } else {
                for b in frame.data() {
                    write!(header, "{b:02X}")?;
                }
            }
            writeln!(
                header,
                " {:?} {}",
                e.outcome,
                e.mailbox.map_or(-1, i32::from)
            )?;
        }

        let chip = match chip_request {
            Some(Snapshot::Eeprom(format)) => {
                Some(std::borrow::Cow::Owned(eeprom.snapshot(format).to_vec()))
            }
            Some(Snapshot::DataFlash) => Some(std::borrow::Cow::Borrowed(p.data_flash())),
            None => None,
        };
        let header = String::from_utf8(header).map_err(io::Error::other)?;
        Ok(Reply {
            header,
            display: self.bench.display.as_ref(),
            pixels,
            chip,
            traffic,
            csv: report,
        })
    }
}

/// A completed run or step. Raw pixel bytes may be empty if the display
/// is unchanged. Session::bench exposes the full most recent frame.
pub struct Reply<'a> {
    pub header: String,
    /// Full current scanout even when the wire format omits unchanged pixels.
    pub display: Option<&'a display::Framebuffer>,
    pub pixels: &'a [u8],
    pub chip: Option<std::borrow::Cow<'a, [u8]>>,
    pub traffic: Vec<ipc_core::Traffic>,
    pub csv: Vec<u8>,
}
impl Reply<'_> {
    pub fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        self.header
            .lines()
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .skip(1)
            .filter_map(|token| token.split_once('='))
    }
    pub fn failure(&self) -> Option<&str> {
        self.header.lines().find_map(|s| s.strip_prefix('!'))
    }
    pub fn write_to(&self, w: &mut impl Write) -> io::Result<()> {
        let len = u32::try_from(self.header.len())
            .map_err(|_| io::Error::other("session header too large"))?;
        w.write_all(&len.to_be_bytes())?;
        w.write_all(self.header.as_bytes())?;
        w.write_all(self.pixels)?;
        if let Some(chip) = &self.chip {
            w.write_all(chip)?
        }
        w.write_all(&self.csv)?;
        w.flush()
    }
}
