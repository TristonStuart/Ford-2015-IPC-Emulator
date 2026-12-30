//! Provisional MPC5606S-family peripherals. Register access is big endian.
//! The CPU and vehicle are separate and never inspected by a peripheral.
mod adc;
mod clocks;
mod dcu;
mod dma;
mod emios;
mod flash;
mod flexcan;
mod gpio;
mod i2c;
pub use i2c::Activity as I2cActivity;
mod interrupts;
mod mode_entry;
mod motor;
pub use motor::Motor;
mod registers;
mod reset;
mod sgl;
mod stepper;
mod stm;
mod timers;
mod wakeup;
mod watchdog;

use can::{Channel, Frame, Node, Outcome, Traffic};
pub use clocks::{ClockConfig, REFERENCE_HZ};
pub use dma::Beat;
use e200::{Access, BusFault, FaultKind, Width};
pub use emios::ChannelState as EmiosChannel;
pub use flexcan::Statistics as CanStatistics;
pub use mode_entry::ClockPhase;
use registers::*;
pub use sgl::Signal as SoundSignal;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    #[default]
    Strict,
    Compatibility,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Hits {
    pub first_tick: u64,
    pub reads: u64,
    pub writes: u64,
}
/// Host observation, separate from the provisional reset-cause register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetCause {
    Software,
    Checkstop,
    WatchdogExpired,
    WatchdogAccess,
    Host,
}

pub struct Tick {
    pub frame_due: bool,
    pub transmitted: Vec<Frame>,
    pub traffic: Vec<Traffic>,
}

#[derive(Clone)]
pub struct Peripherals {
    r: Registers,
    clocks: mode_entry::ModeEntry,
    watchdog: watchdog::Watchdog,
    disable: reset::Disable,
    irq: interrupts::Interrupts,
    timers: timers::Timers,
    stm: stm::SystemTimer,
    adc: adc::Adc,
    emios: emios::Emios,
    sound: sgl::Sound,
    display: dcu::ScanClock,
    stepper: stepper::Stepper,
    motors: motor::Driver,
    can: [flexcan::Port; 2],
    mode: Coverage,
    pub unmodeled: BTreeMap<u32, Hits>,
    /// Bus errors from the selected device map, separate from unknown MMIO.
    pub transfer_errors: BTreeMap<u32, Hits>,
    pub reset_requested: Option<ResetCause>,
    i2c: [i2c::Port; 4],
    dma: dma::Engine,
    pub dma_count: u64,
}
impl Peripherals {
    pub fn new(mode: Coverage) -> Self {
        Self::with_clocks(mode, ClockConfig::default())
    }
    pub fn with_clocks(mode: Coverage, profile: ClockConfig) -> Self {
        Self {
            r: Registers::cold(),
            clocks: mode_entry::ModeEntry::new(profile, 0),
            watchdog: Default::default(),
            disable: Default::default(),
            irq: Default::default(),
            timers: Default::default(),
            stm: Default::default(),
            adc: Default::default(),
            emios: Default::default(),
            sound: Default::default(),
            display: Default::default(),
            stepper: Default::default(),
            motors: Default::default(),
            can: Channel::ALL.map(flexcan::Port::new),
            mode,
            unmodeled: Default::default(),
            transfer_errors: Default::default(),
            reset_requested: None,
            dma_count: 0,
            i2c: Default::default(),
            dma: Default::default(),
        }
    }
    pub fn coverage_mode(&self) -> Coverage {
        self.mode
    }
    pub fn motors(&self) -> &[Motor; 6] {
        &self.motors.motors
    }
    pub fn attach_i2c(&mut self, port: usize, address: u8, data: [u8; 256]) -> bool {
        self.i2c
            .get_mut(port)
            .is_some_and(|p| p.attach(address, data))
    }
    pub fn i2c_memory(&self, port: usize, address: u8) -> Option<&[u8; 256]> {
        self.i2c.get(port)?.contents(address)
    }
    pub fn i2c_activity(&self, port: usize) -> Option<I2cActivity> {
        Some(self.i2c.get(port)?.stats)
    }
    fn sync_i2c(&mut self, index: usize, now: u64) {
        let levels = self.i2c[index].sync(&self.r, &mut self.irq, index);
        for (i, high) in levels.into_iter().enumerate() {
            self.dma
                .request_line(&mut self.r, (7 + index * 2 + i) as u8, high, now);
        }
    }
    pub fn system_hz(&self) -> u32 {
        self.clocks.domain.hz()
    }
    pub fn clock_phase(&self) -> ClockPhase {
        self.clocks.phase()
    }
    pub fn mode_transitions(&self) -> u64 {
        self.clocks.transitions
    }
    pub fn clock_profile(&self) -> ClockConfig {
        self.clocks.profile
    }
    pub fn ticks_for_cpu(&mut self, cycles: u32) -> u64 {
        self.clocks.domain.elapsed_ticks(cycles)
    }
    pub fn checkstop_resets(&self) -> bool {
        self.r.half(reset::FERD) & reset::CHECKSTOP == 0
    }
    pub fn functional_reset(&mut self) {
        self.reset_at(ResetCause::Host, 0)
    }
    pub fn reset_at(&mut self, cause: ResetCause, now: u64) {
        let (functional, destructive) = reset::latches(&self.r, cause);
        let profile = self.clocks.profile;
        let transitions = self.clocks.transitions;
        let counts = std::mem::take(&mut self.unmodeled);
        let errors = std::mem::take(&mut self.transfer_errors);
        let dma = self.dma_count;
        let rates = self.can.each_ref().map(|port| port.stats().wire_rate);
        let mut i2c = std::mem::take(&mut self.i2c);
        for port in &mut i2c {
            port.reset();
        }
        let analog = self.adc.inputs;
        let disable = self.disable;
        *self = Self::new(self.mode);
        for (port, rate) in self.can.iter_mut().zip(rates) {
            port.set_rate(rate);
        }
        self.i2c = i2c;
        self.adc.inputs = analog;
        self.disable = disable;
        disable.restore(&mut self.r);
        self.unmodeled = counts;
        self.transfer_errors = errors;
        self.dma_count = dma;
        self.dma.completed = dma;
        self.clocks = mode_entry::ModeEntry::new(profile, now);
        self.clocks.transitions = transitions;
        self.r.set(reset::FES, Width::Half, functional);
        self.r.set(reset::DES, Width::Half, destructive);
    }
    pub const fn mapped(a: u32) -> bool {
        matches!(a,0xc3f80000..=0xc3ffffff|0xffe00000..=0xffffffff)
    }
    fn check(a: u32, w: Width, access: Access) -> Result<(), BusFault> {
        if !Self::mapped(a) || !a.checked_add(w as u32 - 1).is_some_and(Self::mapped) {
            return Err(BusFault {
                address: a,
                width: w,
                access,
                kind: FaultKind::Unmapped,
            });
        }
        Ok(())
    }
    /// Passive storage view, including registers with read side effects.
    pub fn peek(&self, a: u32, w: Width) -> Option<u32> {
        Self::check(a, w, Access::Read).ok()?;
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w).ok();
        }
        if (emios::BASE..emios::END).contains(&a) {
            return self.emios.read(a, w, 0).ok();
        }
        Some(self.r.read(a, w))
    }
    /// Observe the current board tick without acknowledging interrupts,
    /// clearing result flags or advancing any device. PIT, STM and eMIOS counters
    /// are derived from time. Other registers use their storage view.
    pub fn peek_at(&self, a: u32, w: Width, now: u64) -> Option<u32> {
        if (emios::BASE..emios::END).contains(&a) {
            return self.emios.read(a, w, now).ok();
        }
        if (flexcan::FIRST..flexcan::END).contains(&a)
            && (a & 0x3ffc) == 8
            && flexcan::handles(a, w)
        {
            return Some(self.can[flexcan::index(a)].timer_value(a, w, now));
        }
        if stepper::handles(a, w) {
            return Some(self.stepper.read(&self.r, a, self.clocks.domain.at(now)));
        }
        if timers::handles(a, w) {
            Some(self.timers.read(&self.r, a, self.clocks.domain.at(now)))
        } else if a == STM + 4 && w == Width::Word {
            Some(self.stm.count(&self.r, self.clocks.domain.at(now)))
        } else {
            self.peek(a, w)
        }
    }
    /// [MODEL BUS-01] Transfer errors from this profile reach the CPU in
    /// strict mode. Unknown operations remain distinct host coverage stops.
    /// [MODEL BUS-02] Compatibility explicitly suppresses the response,
    /// records the address, discards writes and returns zero on reads.
    fn register_fault(
        &mut self,
        a: u32,
        width: Width,
        access: Access,
        kind: FaultKind,
        now: u64,
    ) -> Result<(), BusFault> {
        let map = if kind == FaultKind::TransferError {
            &mut self.transfer_errors
        } else {
            &mut self.unmodeled
        };
        let hits = map.entry(a).or_insert(Hits {
            first_tick: now,
            ..Hits::default()
        });
        if access == Access::Read {
            hits.reads += 1;
        } else {
            hits.writes += 1;
        }
        if self.mode == Coverage::Strict {
            return Err(BusFault {
                address: a,
                width,
                access,
                kind,
            });
        }
        Ok(())
    }
    fn coverage(&mut self, a: u32, w: Width, access: Access, now: u64) -> Result<(), BusFault> {
        Self::check(a, w, access)?;
        // [MODEL REG-01] These modeled blocks have partial register semantics.
        // Access elsewhere either stops or is counted as a compatibility fallback.
        let known = matches!(
            a,
            0xffe7c000..=0xffe7ffff | 0xfffa8104 | 0xfffa815c | 0xfffa8160
        );
        if !known {
            self.register_fault(a, w, access, FaultKind::UnsupportedRegister, now)?;
        }
        Ok(())
    }
    /// Clocked counter view at the board's current reference tick.
    pub fn emios_channel(&self, module: u8, channel: u8, now: u64) -> Option<EmiosChannel> {
        self.emios.state(module, channel, now)
    }
    /// Active SIUL alternate output as (module, channel, level).
    pub fn emios_pin(&self, pin: u8) -> Option<(u8, u8, bool)> {
        self.emios.output(&self.r, pin)
    }
    fn sync_aux_clocks(&mut self, now: u64) {
        let sources = self.clocks.profile.emios_clocks(&self.r);
        let sys = self.system_hz();
        self.emios.clocks(&mut self.irq, now, sources, sys);
        self.sync_can_clocks(now);
    }
    fn sync_can_clocks(&mut self, now: u64) {
        let hz = self.system_hz();
        let osc = if self.r.word(ME) & 32 != 0 {
            self.clocks
                .profile
                .crystal_hz
                .map_or(0, std::num::NonZeroU32::get)
        } else {
            0
        };
        for port in &mut self.can {
            port.clock(&self.r, hz, osc, now);
        }
    }
    /// Set a physical input in 10-bit ADC codes. Invalid channels and
    /// out-of-range levels return false and leave the level unchanged.
    pub fn drive_analog(&mut self, channel: u8, value: u16) -> bool {
        self.adc.drive(channel, value)
    }
    pub fn drive_pin(&mut self, pin: u8, high: bool) {
        if self.r.read(0xc3f90800 + u32::from(pin), Width::Byte) != u32::from(high) {
            wakeup::edge(&mut self.r, &mut self.irq, pin, high);
            gpio::drive(&mut self.r, &mut self.irq, pin, high);
            self.emios.refresh_inputs(&self.r, &mut self.irq);
        }
    }
    pub fn wakeup_requested(&self) -> bool {
        wakeup::request(&self.r)
    }
    fn sync_clock_irqs(&mut self) {
        let asserted = self.r.word(ME + 12) & self.r.word(ME + 16);
        let crystal = self.r.word(CGM);
        for (n, active) in [
            (52, asserted & 1 != 0),
            (53, asserted & 4 != 0),
            (54, asserted & 8 != 0),
            (57, crystal & 0x8080 == 0x8080),
        ] {
            if active {
                self.irq.raise(n)
            } else {
                self.irq.clear(n)
            }
        }
    }
    pub fn sound_signal(&self, at: u64) -> SoundSignal {
        self.sound.signal(at)
    }
    pub fn sound_pin(&self, pin: u8) -> Option<bool> {
        sgl::routed(&self.r, pin).then(|| self.sound.high())
    }
    pub fn output_pin(&self, pin: u8) -> bool {
        self.sound_pin(pin) == Some(true)
            || gpio::output(&self.r, pin)
            || self.emios_pin(pin).is_some_and(|(_, _, high)| high)
    }
    pub fn read(&mut self, a: u32, w: Width, now: u64) -> Result<u32, BusFault> {
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w);
        }
        if matches!(a, flash::FLASH0 | flash::FLASH1) && w == Width::Word {
            return Ok(self.r.word(a));
        }
        if (gpio::SIUL..gpio::SIUL + 0x4000).contains(&a)
            && gpio::readable(a, w)
            && (a & 3) + w as u32 <= 4
        {
            return Ok(self.r.read(a, w));
        }
        if (wakeup::BASE..wakeup::BASE + 0x4000).contains(&a) && wakeup::readable(a, w) {
            return Ok(self.r.read(a, w));
        }
        let aligned = (a & 3) + w as u32 <= 4;
        if aligned
            && ((ME..ME + 0x4000).contains(&a) && mode_entry::readable(a, w)
                || (CGM..CGM + 0x4000).contains(&a) && clocks::readable(a & !3)
                || (reset::FES..reset::FES + 4).contains(&a)
                || ((reset::FERD..reset::FERD + 2).contains(&a) && w != Width::Word))
        {
            return Ok(self.r.read(a, w));
        }
        if (INTC..INTC + 0x4000).contains(&a) && interrupts::handles(a, w) {
            return Ok(self.irq.read(&mut self.r, a, w));
        }
        if stm::handles(a, w) {
            return Ok(if a == STM + 4 {
                self.stm.count(&self.r, self.clocks.domain.at(now))
            } else {
                self.r.word(a)
            });
        }
        if (adc::BASE..adc::BASE + 0x4000).contains(&a) && adc::handles(a, w) {
            return Ok(adc::read(&mut self.r, a));
        }
        if timers::handles(a, w) {
            return Ok(self.timers.read(&self.r, a, self.clocks.domain.at(now)));
        }
        if (emios::BASE..emios::END).contains(&a) {
            return match self.emios.read(a, w, now) {
                Ok(v) => Ok(v),
                Err(kind) => {
                    self.register_fault(a, w, Access::Read, kind, now)?;
                    Ok(0)
                }
            };
        }
        if sgl::handles(a, w) {
            return Ok(self.r.word(a));
        }
        if (flexcan::FIRST..flexcan::END).contains(&a) && flexcan::handles(a, w) {
            return Ok(self.can[flexcan::index(a)].read(&mut self.r, &mut self.irq, a, w, now));
        }
        if stepper::handles(a, w) {
            return Ok(self.stepper.read(&self.r, a, self.clocks.domain.at(now)));
        }
        if (motor::BASE..motor::BASE + 0x100).contains(&a) && motor::handles(a, w) {
            return Ok(self.r.read(a, w));
        }
        if dma::handles(a, w) {
            return Ok(self.r.read(a, w));
        }
        if let Some(i) = i2c::index(a, w) {
            let value = self.r.read(a, w);
            if a & 0x3fff == 4 {
                let at = self.clocks.domain.at(now);
                self.i2c[i].receive(&mut self.r, i, at);
                self.sync_i2c(i, at);
            }
            return Ok(value);
        }
        self.coverage(a, w, Access::Read, now)?;
        Ok(self.r.read(a, w))
    }
    pub fn write(&mut self, a: u32, w: Width, v: u32, now: u64) -> Result<(), BusFault> {
        if watchdog::Watchdog::contains(a) {
            if self.watchdog.write(a, w, v, now)? {
                self.reset_requested = Some(ResetCause::WatchdogAccess)
            }
            if !self.watchdog.irq() {
                self.irq.clear(28)
            }
            return Ok(());
        }
        if (a & 3) + w as u32 <= 4 {
            if matches!(a, flash::FLASH0 | flash::FLASH1)
                && w == Width::Word
                && flash::write(&mut self.r, a, v)
            {
                return Ok(());
            }
            if (gpio::SIUL..gpio::SIUL + 0x4000).contains(&a)
                && gpio::write(&mut self.r, &mut self.irq, a, w, v)
            {
                if matches!(a-gpio::SIUL,0x40..=0x149|0x500..=0x52b) {
                    self.emios.refresh_inputs(&self.r, &mut self.irq);
                }
                return Ok(());
            }
            if (wakeup::BASE..wakeup::BASE + 0x4000).contains(&a)
                && wakeup::write(&mut self.r, &mut self.irq, a, w, v)
            {
                return Ok(());
            }
            if (ME..ME + 0x4000).contains(&a) {
                match self.clocks.write(&mut self.r, a, w, v, now) {
                    mode_entry::Write::Accepted => {
                        self.sync_clock_irqs();
                        return Ok(());
                    }
                    mode_entry::Write::Reset => {
                        self.reset_requested = Some(ResetCause::Software);
                        return Ok(());
                    }
                    mode_entry::Write::Unsupported => {}
                }
            }
            if (CGM..CGM + 0x4000).contains(&a) {
                let shift = 8 * (4 - w as u32 - (a & 3));
                if clocks::write(
                    &mut self.r,
                    a & !3,
                    w.mask() << shift,
                    (v & w.mask()) << shift,
                ) {
                    self.sync_clock_irqs();
                    self.sync_aux_clocks(now);
                    return Ok(());
                }
            }
            if (reset::FERD..reset::FERD + 2).contains(&a)
                && w != Width::Word
                && self.disable.write(&mut self.r, a, w, v)
            {
                return Ok(());
            }
            if (reset::FES..reset::FES + 4).contains(&a) {
                reset::clear(&mut self.r, a, w, v);
                return Ok(());
            }
        }
        if (INTC..INTC + 0x4000).contains(&a) && interrupts::handles(a, w) {
            self.irq.write(&mut self.r, a, w, v);
            return Ok(());
        }
        if stm::handles(a, w) {
            self.stm
                .write(&mut self.r, &mut self.irq, a, v, self.clocks.domain.at(now));
            return Ok(());
        }
        if (adc::BASE..adc::BASE + 0x4000).contains(&a)
            && adc::handles(a, w)
            && self
                .adc
                .write(&mut self.r, &mut self.irq, a, v, self.clocks.domain.at(now))
        {
            return Ok(());
        }
        if timers::handles(a, w) {
            self.timers
                .write(&mut self.r, &mut self.irq, a, v, self.clocks.domain.at(now));
            return Ok(());
        }
        if (emios::BASE..emios::END).contains(&a) {
            if let Err(kind) = self.emios.write(&mut self.irq, a, w, v, now) {
                self.register_fault(a, w, Access::Write, kind, now)?;
            }
            self.sound.sample(&self.emios, now);
            return Ok(());
        }
        if sgl::handles(a, w) {
            self.sound
                .write(&mut self.r, &mut self.irq, a, v, self.clocks.domain.at(now));
            self.sound.sample(&self.emios, now);
            return Ok(());
        }
        if (flexcan::FIRST..flexcan::END).contains(&a) && flexcan::handles(a, w) {
            if !self.can[flexcan::index(a)].write(&mut self.r, &mut self.irq, a, w, v, now) {
                self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
            }
            if a & 0x3fff < 8 {
                self.sync_can_clocks(now)
            }
            return Ok(());
        }
        if stepper::handles(a, w) {
            self.stepper
                .write(&mut self.r, &mut self.irq, a, v, self.clocks.domain.at(now));
            return Ok(());
        }
        if (motor::BASE..motor::BASE + 0x100).contains(&a) && motor::handles(a, w) {
            self.motors.write(
                &mut self.r,
                &mut self.irq,
                a,
                w,
                v,
                self.clocks.domain.at(now),
            );
            return Ok(());
        }
        if dma::handles(a, w) {
            if !self.dma.write(
                &mut self.r,
                &mut self.irq,
                a,
                w,
                v,
                self.clocks.domain.at(now),
            ) {
                self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
            }
            return Ok(());
        }
        if let Some(i) = i2c::index(a, w) {
            let at = self.clocks.domain.at(now);
            if self.i2c[i].write(&mut self.r, i, a & 0x3fff, v, at) {
                self.sync_i2c(i, at);
                return Ok(());
            }
        }
        self.coverage(a, w, Access::Write, now)?;
        let r = &mut self.r;
        let old = r.read(a, w);
        r.set(a, w, v);
        if a == DCU + 0x1ec {
            r.set(a, w, old & !v);
        }
        // [MODEL QSPI-01] The initial identification operation completes
        // immediately. No timed serial flash command sequencer yet.
        if a == 0xfffa8104 && w == Width::Word && v == 0x10035 {
            r.put(0xfffa815c, r.word(0xfffa815c) | 0x10000)
        }
        if a == 0xfffa8160 && w == Width::Word && v & 0x10000 != 0 {
            r.put(0xfffa815c, r.word(0xfffa815c) & !0x10000)
        }

        if a == DCU + 0x1d0 {
            self.display.mode(v, now)
        }
        Ok(())
    }
    /// Return the next outstanding bus operation, updating descriptor
    /// arbitration and completion state as necessary. Complete each returned
    /// operation exactly once before polling again.
    pub fn poll_dma(&mut self, now: u64) -> Option<Beat> {
        let beat = self
            .dma
            .poll(&mut self.r, &mut self.irq, self.clocks.domain.at(now));
        self.dma_count = self.dma.completed;
        beat
    }
    pub fn complete_dma(&mut self, result: Result<u32, BusFault>) -> Result<(), BusFault> {
        self.dma.complete(&mut self.r, &mut self.irq, result)
    }
    /// Level-sensitive peripheral request into DMAMUX, source 1 through 55.
    pub fn dma_request(&mut self, source: u8, on: bool, now: u64) -> bool {
        if !(1..=55).contains(&source) {
            return false;
        }
        self.dma
            .request_line(&mut self.r, source, on, self.clocks.domain.at(now));
        true
    }
    pub fn receive(&mut self, f: Frame, now: u64) -> bool {
        self.receive_on(Channel::Can1, f, now)
    }
    /// Immediate delivery of a completed frame, for device-level callers.
    /// Use enqueue for arbitration and timed delivery.
    pub fn receive_on(&mut self, bus: Channel, f: Frame, now: u64) -> bool {
        self.can[bus as usize].inject(&mut self.r, &mut self.irq, f, now)
    }
    pub fn enqueue(&mut self, bus: Channel, source: Node, f: Frame, now: u64) {
        self.can[bus as usize].enqueue(source, f, now);
    }
    pub fn can_stats(&self, bus: Channel) -> CanStatistics {
        self.can[bus as usize].stats()
    }
    pub fn set_wire_rate(&mut self, bus: Channel, rate: u32) -> bool {
        self.can[bus as usize].set_rate(rate)
    }
    pub fn deadline(&self) -> u64 {
        self.clocks
            .domain
            .time_of(
                self.timers
                    .next()
                    .min(self.stm.next())
                    .min(self.adc.due)
                    .min(self.stepper.deadline())
                    .min(self.dma.next)
                    .min(self.i2c.iter().map(|s| s.due).min().unwrap())
                    .min(self.motors.deadline()),
            )
            .min(self.clocks.domain.time_of(self.sound.deadline()))
            .min(self.emios.deadline())
            .min(self.clocks.deadline())
            .min(self.watchdog.deadline())
            .min(self.can[0].deadline())
            .min(self.can[1].deadline())
            .min(self.display.deadline())
    }
    pub fn hardware_vectors(&self) -> bool {
        interrupts::hardware_vectors(&self.r)
    }
    pub fn interrupt(&mut self) -> Option<u16> {
        self.irq.next(&mut self.r)
    }
    pub fn advance(&mut self, time: u64) -> Tick {
        if self.watchdog.expired(time) {
            self.reset_requested = Some(ResetCause::WatchdogExpired)
        } else if self.watchdog.irq() {
            self.irq.raise(28)
        }
        // Settle both banks at each edge before sampling the mixer. A
        // complete pulse may be shorter than one guest instruction.
        loop {
            let clock = self.clocks.deadline();
            let sound = self.clocks.domain.time_of(self.sound.deadline());
            let at = clock.min(self.emios.deadline()).min(sound);
            if at > time || at == u64::MAX {
                break;
            }
            if at == clock {
                self.clocks.advance(&mut self.r, at);
                self.sync_aux_clocks(at);
                self.sync_clock_irqs();
            }
            self.emios.advance(&mut self.irq, at);
            if at == sound {
                self.sound
                    .advance(&mut self.r, &mut self.irq, self.clocks.domain.at(at));
            }
            self.sound.sample(&self.emios, at);
        }
        let mut traffic = Vec::new();
        for port in &mut self.can {
            port.advance(&mut self.r, &mut self.irq, time, &mut traffic);
        }
        if traffic.len() > 1 {
            traffic.sort_by_key(|e| e.transfer.end);
        }
        let transmitted = traffic
            .iter()
            .filter(|e| e.channel == Channel::Can1 && e.outcome == Outcome::Sent)
            .map(|e| e.transfer.frame)
            .collect();
        let sysclk = self.clocks.domain.at(time);
        for i in 0..4 {
            let at = self.i2c[i].due;
            if at <= sysclk && at != u64::MAX {
                self.i2c[i].advance(&mut self.r, i);
                self.sync_i2c(i, at);
            }
        }
        self.timers.advance(&mut self.r, &mut self.irq, sysclk);
        self.stm.advance(&mut self.r, &mut self.irq, sysclk);
        self.adc.advance(&mut self.r, &mut self.irq, sysclk);
        self.stepper.advance(&mut self.r, &mut self.irq, sysclk);
        self.motors.advance(&mut self.r, &mut self.irq, sysclk);
        let frame_due = self.display.advance(&mut self.r, &mut self.irq, time);
        Tick {
            frame_due,
            transmitted,
            traffic,
        }
    }
}
