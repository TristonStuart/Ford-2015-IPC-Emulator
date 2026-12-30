//! Provisional MPC5606S-family peripherals. Register access is big endian.
//! The CPU and vehicle are separate and never inspected by a peripheral.
mod adc;
mod can_sampler;
mod clocks;
mod dcu;
mod dma;
mod ecsm;
mod emios;
mod flash;
mod flexcan;
mod gates;
mod gpio;
mod i2c;
mod lcd;
mod linflex;
mod quadspi;
mod rtc;
mod spi;
pub use i2c::Activity as I2cActivity;
pub use spi::Status as SpiActivity;
mod interrupts;
mod mmio;
mod mode_entry;
mod motor;
mod scheduler;
pub use motor::Motor;
mod registers;
mod reset;
mod sgl;
mod standby;
mod stepper;
mod stm;
mod timers;
mod wakeup;
mod watchdog;

use can::{Channel, Frame, Node, Traffic};
pub use clocks::{ClockConfig, REFERENCE_HZ};
pub use dcu::Raster;
pub use dma::Beat;
use e200::{BusFault, Width};
pub use emios::ChannelState as EmiosChannel;
pub use flash::layout::{
    Bank as FlashBank, CODE_SIZE as CODE_FLASH_SIZE, DATA_BASE as DATA_FLASH_BASE,
    DATA_SIZE as DATA_FLASH_SIZE,
};
pub use flash::sequencer::{Activity as FlashActivity, Phase as FlashPhase};
pub type DataFlashActivity = FlashActivity;
pub type DataFlashPhase = FlashPhase;
pub use flash::timing::ReadBuffers;
pub use flexcan::{BusOffHistory, Statistics as CanStatistics};
pub use mmio::DeviceRead;
pub use mode_entry::ClockPhase;
pub use quadspi::Statistics as QuadSpiStatistics;
pub use quadspi::ahb::{
    Activity as GraphicsActivity, Master as GraphicsMaster, MasterActivity as GraphicsPortActivity,
};
use registers::*;
pub use sgl::Signal as SoundSignal;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    #[default]
    Strict,
    /// Opt-in experiment. Only writes to missing channel/filter banks
    /// are treated as acknowledged and discarded. See MAP-01.
    AssumeUnusedWrites,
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
    StandbyWake,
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
    gates: gates::Gates,
    watchdog: watchdog::Watchdog,
    disable: reset::Disable,
    irq: interrupts::Interrupts,
    timers: timers::Timers,
    stm: stm::SystemTimer,
    adc: adc::Adc,
    sampler: can_sampler::Sampler,
    rtc: rtc::Counter,
    lcd: lcd::SegmentLcd,
    emios: emios::Emios,
    sound: sgl::Sound,
    display: dcu::ScanClock,
    stepper: stepper::Stepper,
    motors: motor::Driver,
    can: [flexcan::Port; 2],
    mode: Coverage,
    pub unmodeled: BTreeMap<u32, Hits>,
    pub assumed_writes: BTreeMap<u32, Hits>,
    /// Bus errors from the selected device map, separate from unknown MMIO.
    pub transfer_errors: BTreeMap<u32, Hits>,
    pub reset_requested: Option<ResetCause>,
    i2c: [i2c::Port; 4],
    spi: [spi::Port; 3],
    quad: quadspi::Flash,
    dma: dma::Engine,
    dma_wait: Option<BusFault>,
    flash: flash::Flash,
    pub dma_count: u64,
}
impl Peripherals {
    pub fn new(mode: Coverage) -> Self {
        Self::with_clocks(mode, ClockConfig::default())
    }
    pub fn with_clocks(mode: Coverage, profile: ClockConfig) -> Self {
        Self::from_drun(mode, profile, 0)
    }
    /// For an isolated peripheral bench that starts from an already
    /// configured DRUN clock policy. The FR33 reset path always uses
    /// the cold reset value of zero. A controller reset clears the policy.
    pub fn from_drun(mode: Coverage, profile: ClockConfig, run_pc0: u8) -> Self {
        let mut r = Registers::cold();
        mode_entry::initialize_drun(&mut r, run_pc0);
        let mut gates = gates::Gates::default();
        gates.latch(&r, 0, 0);
        let mut dma = dma::Engine::default();
        dma.set_mux_clock(&mut r, gates[gates::MUX].enabled, 0);
        Self {
            r,
            gates,
            clocks: mode_entry::ModeEntry::new(profile, 0),
            watchdog: Default::default(),
            disable: Default::default(),
            irq: Default::default(),
            timers: Default::default(),
            stm: Default::default(),
            adc: Default::default(),
            sampler: Default::default(),
            rtc: Default::default(),
            lcd: Default::default(),
            emios: Default::default(),
            sound: Default::default(),
            display: Default::default(),
            stepper: Default::default(),
            motors: Default::default(),
            can: Channel::ALL.map(flexcan::Port::new),
            mode,
            unmodeled: Default::default(),
            assumed_writes: Default::default(),
            transfer_errors: Default::default(),
            reset_requested: None,
            dma_count: 0,
            dma_wait: None,
            flash: Default::default(),
            i2c: Default::default(),
            spi: Default::default(),
            quad: Default::default(),
            dma,
        }
    }
    pub fn peripheral_masks(&self) -> [u32; 4] {
        std::array::from_fn(|i| self.r.word(ME + 0x60 + 4 * i as u32))
    }
    /// Clock policy latched in ME_PS. None denotes an unknown PCTL index.
    pub fn peripheral_active(&self, index: u8) -> Option<bool> {
        mode_entry::PCTL
            .contains(&u32::from(index))
            .then(|| self.gates[index as usize].enabled)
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
    pub fn attach_i2c_device<D: i2c_bus::Device + Clone>(
        &mut self,
        port: usize,
        address: u8,
        device: D,
    ) -> bool {
        self.i2c
            .get_mut(port)
            .is_some_and(|p| p.bus.attach(address, device))
    }
    pub fn i2c_bus(&self, port: usize) -> Option<&i2c_bus::Bus> {
        self.i2c.get(port).map(|p| &p.bus)
    }
    pub fn i2c_memory(&self, port: usize, address: u8) -> Option<&[u8; 256]> {
        self.i2c.get(port)?.contents(address)
    }
    pub fn i2c_activity(&self, port: usize) -> Option<I2cActivity> {
        Some(self.i2c.get(port)?.stats)
    }
    fn sync_i2c(&mut self, index: usize, now: u64) {
        let levels = self.i2c[index].sync(&self.r, &mut self.irq, index);
        let enabled = self.gates[gates::I2C[index]].enabled;
        for (i, high) in levels.into_iter().enumerate() {
            self.dma
                .request_line(&mut self.r, (7 + index * 2 + i) as u8, enabled && high, now);
        }
    }
    pub fn lin_baud(&self, port: usize) -> Option<u32> {
        if !self.gates[*gates::LIN.get(port)?].enabled {
            return None;
        }
        let divider = self.r.word(CGM + 0x37c) >> 24;
        if divider & 128 == 0 {
            return None;
        }
        linflex::baud(&self.r, port, self.system_hz() / ((divider & 15) + 1))
    }
    pub fn receive_lin(&mut self, id: u8, bytes: &[u8]) -> bool {
        if self.lin_baud(0).is_none() {
            return false;
        }
        linflex::accept(&mut self.r, &mut self.irq, id, bytes)
    }
    pub fn attach_graphics(&mut self, bytes: std::sync::Arc<[u8]>) -> bool {
        self.quad.attach(bytes)
    }
    /// Passive, committed user array. A controller reset does not
    /// remove power from an already programming external device.
    pub fn graphics_device(&self) -> &serial_nor::Device {
        &self.quad.device
    }
    pub fn observe_graphics_read(&mut self) {
        self.quad.count_busy_read()
    }
    pub fn serial_window(&self, a: u32, w: Width) -> Option<u32> {
        self.quad.window(&self.r, a, w)
    }
    pub fn graphics_activity(&self) -> GraphicsActivity {
        self.quad.graphics_activity()
    }
    pub fn graphics_clock_stopped(&self) -> bool {
        !self.gates.quad().enabled && self.clocks.deadline() == u64::MAX
    }
    pub fn transfer_pending(&self, master: GraphicsMaster, address: u32) -> bool {
        if (0x8000_0000..=0x80ff_ffff).contains(&address) {
            self.quad.mapped_held(master)
        } else {
            self.flash.busy() && FlashBank::for_address(address) == self.flash.active
        }
    }
    pub fn quadspi_activity(&self) -> QuadSpiStatistics {
        self.quad.stats()
    }
    /// Serial flash ARDB transfer by a DMA master. None means use
    /// the normal bus path without automatic pop.
    pub fn serial_dma_window(&mut self, a: u32, w: Width, now: u64) -> Option<u32> {
        let value = self.quad.dma_read(&mut self.r, a, w)?;
        self.sync_spi(2, self.clocks.domain.at(now));
        Some(value)
    }
    pub fn spi_activity(&self, i: usize) -> Option<SpiActivity> {
        Some(self.spi.get(i)?.stats)
    }
    pub fn spi_input(&mut self, i: usize, level: u16) -> bool {
        if let Some(port) = self.spi.get_mut(i) {
            port.input = level;
            true
        } else {
            false
        }
    }
    fn sync_spi(&mut self, index: usize, sys: u64) {
        let mut levels = self.spi[index].sync(&self.r, &mut self.irq, index);
        if index == 2 {
            if self.r.word(quadspi::BASE) & 128 != 0 {
                // PXD10RM Table 13-4. DSPI RFDF and serial flash
                // RBDF share receive request source 6, never both.
                levels[1] = quadspi::Flash::sync(&self.r, &mut self.irq);
            } else {
                self.irq.clear(206);
            }
        }
        let enabled = self.gates[gates::SPI[index]].enabled;
        for (i, active) in levels.into_iter().enumerate() {
            self.dma.request_line(
                &mut self.r,
                (1 + index * 2 + i) as u8,
                enabled && active,
                sys,
            );
        }
    }
    /// Attach initial bytes while creating a board. Never write
    /// through a caller's buffer or change an active operation.
    pub fn initialize_data_flash(&mut self, input: &[u8; DATA_FLASH_SIZE]) -> bool {
        if self.data_flash_phase() != FlashPhase::Idle {
            return false;
        }
        self.flash.data = std::sync::Arc::from(&input[..]);
        true
    }
    pub fn data_flash(&self) -> &[u8] {
        &self.flash.data
    }
    /// Supply both contiguous user code banks on a new MCU. Checkpoints
    /// and the source keep their own immutable views after a commit.
    pub fn initialize_code_flash(&mut self, input: std::sync::Arc<[u8]>) -> bool {
        if input.len() != CODE_FLASH_SIZE
            || [FlashBank::Code0, FlashBank::Code1]
                .iter()
                .any(|&bank| self.flash_phase(bank) != FlashPhase::Idle)
        {
            return false;
        }
        self.flash.code = input;
        true
    }
    #[inline(always)]
    pub fn code_flash(&self) -> &[u8] {
        &self.flash.code
    }
    /// Includes a suspended erase. Staging alone does not impede reads.
    #[inline(always)]
    pub fn modifying_bank(&self) -> Option<FlashBank> {
        self.flash.active
    }
    pub fn flash_phase(&self, bank: FlashBank) -> FlashPhase {
        self.flash.banks[bank as usize].phase
    }
    pub fn flash_activity(&self, bank: FlashBank) -> FlashActivity {
        self.flash.banks[bank as usize].stats
    }
    pub fn flash_busy(&self) -> bool {
        self.flash.busy()
    }
    pub fn flash_due(&self) -> Option<u64> {
        self.flash.busy().then_some(self.flash.due())
    }
    pub fn data_flash_phase(&self) -> DataFlashPhase {
        self.flash_phase(FlashBank::Data)
    }
    pub fn data_flash_activity(&self) -> DataFlashActivity {
        self.flash_activity(FlashBank::Data)
    }
    pub fn data_flash_busy(&self) -> bool {
        self.flash.banks[FlashBank::Data as usize].busy()
    }
    pub fn data_flash_due(&self) -> Option<u64> {
        self.data_flash_busy().then_some(self.flash.due())
    }
    /// Consume hardware invalidations once at the next processor
    /// transfer. Debugger reads do not consume pending events.
    #[inline]
    pub fn sync_flash_buffers(&mut self, buffers: &mut ReadBuffers) {
        if self.flash.invalidate != 0 {
            for bank in FlashBank::ALL {
                if self.flash.invalidate & (1 << bank as u8) != 0 {
                    buffers.invalidate(bank);
                }
            }
            self.flash.invalidate = 0;
        }
    }
    pub fn flash_read_config(&self) -> [u32; 2] {
        flash::timing::config(&self.r)
    }
    pub fn system_hz(&self) -> u32 {
        self.clocks.domain.hz()
    }
    pub fn in_standby(&self) -> bool {
        self.system_hz() == 0
    }
    pub fn wake_flags(&self) -> u32 {
        self.r.word(wakeup::WISR)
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
    #[inline(always)]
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
        let retained = (cause == ResetCause::StandbyWake).then(|| standby::Retained::capture(self));
        let profile = self.clocks.profile;
        let transitions = self.clocks.transitions;
        let counts = std::mem::take(&mut self.unmodeled);
        let errors = std::mem::take(&mut self.transfer_errors);
        let assumed = std::mem::take(&mut self.assumed_writes);
        let dma = self.dma_count;
        let links = std::mem::replace(&mut self.can, Channel::ALL.map(flexcan::Port::new));
        let mut i2c = std::mem::take(&mut self.i2c);
        for port in &mut i2c {
            port.reset();
        }
        let mut quad = std::mem::take(&mut self.quad);
        quad.chip_tick(&mut self.r, now);
        quad.reset();
        let si = self.spi.each_ref().map(|s| s.input);
        let analog = self.adc.inputs;
        let disable = self.disable;
        self.motors.release();
        let rotors = self.motors.motors;
        self.flash.reset();
        let flash = self.flash.clone();
        *self = Self::new(self.mode);
        self.flash = flash;
        self.motors.motors = rotors;
        for (port, previous) in self.can.iter_mut().zip(links) {
            port.restore_wire(previous, now);
            port.resample(&self.r, now);
        }
        self.i2c = i2c;
        self.quad = quad;
        for (s, input) in self.spi.iter_mut().zip(si) {
            s.input = input;
        }
        self.adc.inputs = analog;
        self.disable = disable;
        disable.restore(&mut self.r);
        self.unmodeled = counts;
        self.transfer_errors = errors;
        self.assumed_writes = assumed;
        self.dma_count = dma;
        self.dma.completed = dma;
        self.clocks = mode_entry::ModeEntry::new(profile, now);
        self.clocks.transitions = transitions;
        self.r.set(reset::FES, Width::Half, functional);
        self.r.set(reset::DES, Width::Half, destructive);
        if let Some(state) = retained {
            state.restore(self, now)
        }
    }
    /// Clocked counter view at the board's current reference tick.
    pub fn emios_channel(&self, module: u8, channel: u8, now: u64) -> Option<EmiosChannel> {
        self.emios.state(module, channel, now)
    }
    pub fn invalid_pwm_reloads(&self) -> u64 {
        self.emios.invalid_reloads()
    }
    /// Active SIUL alternate output as (module, channel, level).
    pub fn emios_pin(&self, pin: u8) -> Option<(u8, u8, bool)> {
        self.emios.output(&self.r, pin)
    }
    /// Last locked raster configuration. Unlike peek(), this is what
    /// the panel uses for the current frame, including its palette.
    pub fn scan_register(&self, offset: u32) -> u32 {
        self.display.register(offset)
    }
    pub fn scan_invalid_layers(&self) -> u16 {
        self.display.selection.invalid
    }
    pub fn scan_cursor_visible(&self) -> bool {
        self.display.selection.cursor
    }
    /// True only while the controller is driving timed scans.
    pub fn panel_active(&self) -> bool {
        self.display.deadline() != u64::MAX
    }
    pub fn raster(&self) -> Option<dcu::Raster> {
        self.display.raster()
    }
    fn sync_aux_clocks(&mut self, now: u64) {
        let source = if self.gates[gates::PANEL].enabled {
            self.clocks.profile.auxiliary(&self.r, CGM + 0x380)
        } else {
            clocks::Clock::OFF
        };
        self.display.clock(source, now);
        let mut sources = self.clocks.profile.emios_clocks(&self.r);
        for (source, index) in sources.iter_mut().zip(gates::EMIOS) {
            if !self.gates[index].enabled {
                *source = clocks::Clock::OFF
            }
        }
        let sys = self.system_hz();
        self.emios.clocks(&mut self.irq, now, sources, sys);
        self.sync_emios_dma(now);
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
        for (port, index) in self.can.iter_mut().zip(gates::CAN) {
            let (sys, osc) = if self.gates[index].enabled {
                (hz, osc)
            } else {
                (0, 0)
            };
            port.clock(&self.r, sys, osc, now);
        }
    }
    /// Set a physical input in 10-bit ADC codes. Invalid channels and
    /// out-of-range levels return false and leave the level unchanged.
    pub fn drive_analog(&mut self, channel: u8, value: u16) -> bool {
        self.adc.drive(channel, value)
    }
    pub fn drive_pin(&mut self, pin: u8, high: bool) {
        self.drive_pin_at(pin, high, 0)
    }
    /// Current reference time matters for pin-triggered DMA arbitration.
    pub fn drive_pin_at(&mut self, pin: u8, high: bool, now: u64) {
        if self.r.read(0xc3f90800 + u32::from(pin), Width::Byte) != u32::from(high) {
            wakeup::edge(&mut self.r, &mut self.irq, pin, high);
            gpio::drive(&mut self.r, &mut self.irq, pin, high);
            self.emios.refresh_inputs(&self.r, &mut self.irq);
            self.sync_emios_dma(now);
        }
    }
    /// Attach a CAN transceiver to a wake-capable input before running.
    /// A peripheral-only fixture has no implicit board connections.
    pub fn set_can_wake_pad(&mut self, bus: Channel, pin: Option<u8>) -> bool {
        self.can[bus as usize].wake_route(pin)
    }
    fn sync_adc_dma(&mut self, sys: u64) {
        self.dma.request_line(
            &mut self.r,
            51,
            self.gates[gates::ADC].enabled && self.adc.request(),
            sys,
        )
    }
    fn sync_emios_dma(&mut self, now: u64) {
        let mut mask = self.dma.timer_routes;
        if mask == 0 {
            return;
        }
        let clocked = gates::EMIOS.map(|index| self.gates[index].enabled);
        let sys = self.clocks.domain.at(now);
        while mask != 0 {
            let source = mask.trailing_zeros() as u8;
            let high = self.emios.request(source, clocked);
            self.dma.request_line(&mut self.r, source, high, sys);
            mask &= mask - 1;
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
        if self.in_standby() {
            return false;
        }
        self.sound_pin(pin) == Some(true)
            || gpio::output(&self.r, pin)
            || self.emios_pin(pin).is_some_and(|(_, _, high)| high)
    }
    /// Return the next outstanding bus operation, updating descriptor
    /// arbitration and completion state as necessary. Complete each returned
    /// operation exactly once before polling again.
    pub fn poll_dma(&mut self, now: u64) -> Option<Beat> {
        if self.in_standby() {
            return None;
        }
        if let Some(fault) = self.dma_wait {
            if self.transfer_pending(GraphicsMaster::Dma, fault.address) {
                return None;
            }
            // Resume this same operand without catching up the time
            // spent waiting as a burst of additional transfers.
            self.dma.next = self.clocks.domain.at(now);
            self.dma_wait = None;
        }
        let beat = self
            .dma
            .poll(&mut self.r, &mut self.irq, self.clocks.domain.at(now));
        if self.dma.acknowledged != 0 {
            let mut flags = std::mem::take(&mut self.dma.acknowledged);
            if flags & (1 << 51) != 0 {
                self.adc.acknowledge(&self.r);
                self.sync_adc_dma(self.clocks.domain.at(now));
                flags &= !(1 << 51);
            }
            while flags != 0 {
                self.emios
                    .acknowledge(&mut self.irq, flags.trailing_zeros() as u8);
                flags &= flags - 1;
            }
            self.sync_emios_dma(now)
        }
        self.dma_count = self.dma.completed;
        beat
    }
    pub fn complete_dma(&mut self, result: Result<u32, BusFault>) -> Result<(), BusFault> {
        if let Err(fault) = result
            && fault.kind == e200::FaultKind::WaitState
        {
            self.dma_wait = Some(fault);
            return Ok(());
        }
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
    /// Change the other nodes' ACK contribution for future attempts
    /// by this controller. In-flight transfers retain the sampled value.
    pub fn set_peer_ack(&mut self, bus: Channel, present: bool) {
        self.can[bus as usize].peer_ack(present)
    }
    /// [ASSUMPTION CAN-09] Readback mismatch within the local
    /// transceiver. Applied at the next local attempt after arbitration.
    /// Incoming traffic and internal loopback remain independent.
    pub fn set_tx_fault(&mut self, bus: Channel, enabled: bool) {
        self.can[bus as usize].tx_fault(enabled)
    }
    pub fn set_playback(&mut self, bus: Channel, playback: can::Playback) {
        self.can[bus as usize].set_playback(playback);
    }
    #[inline]
    pub fn bus_off_history(&self, bus: Channel) -> &BusOffHistory {
        self.can[bus as usize].bus_off_history()
    }
    pub fn can_stats(&self, bus: Channel) -> CanStatistics {
        self.can[bus as usize].stats(&self.r)
    }
    pub fn set_wire_rate(&mut self, bus: Channel, rate: u32) -> bool {
        self.can[bus as usize].set_rate(rate)
    }
}
