//! Register dispatch and bus coverage policy. Device-specific fields live
//! in each peripheral module. Peek paths never mutate the guest state.
use super::*;
use e200::{Access, FaultKind};

/// Result and scheduling hint for a board that caches device deadlines.
/// The hint also applies when the transfer stopped or is waiting.
pub struct DeviceRead {
    pub value: Result<u32, BusFault>,
    pub refresh_deadline: bool,
}

impl Peripherals {
    pub const fn data_flash_address(a: u32) -> bool {
        matches!(FlashBank::for_address(a), Some(FlashBank::Data))
    }
    /// Peripheral bridge addresses only. Direct user-array accesses
    /// use the flash timing controls instead.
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
        if let Some(bank) = FlashBank::for_address(a) {
            return self.flash.peek(bank, a, w);
        }
        Self::check(a, w, Access::Read).ok()?;
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w).ok();
        }
        if (emios::BASE..emios::END).contains(&a) {
            return self.emios.read(a, w, 0).ok();
        }
        if w == Width::Word
            && let Some(reg) = flash::timing_register(a)
        {
            return Some(self.r.word(reg));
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
        if rtc::handles(a, w) {
            return Some(self.rtc.read(&self.r, a, self.gates[gates::RTC].at(now)));
        }
        if stepper::handles(a, w) {
            return Some(self.stepper.read(
                &self.r,
                a,
                self.gates[gates::GAUGE].at(self.clocks.domain.at(now)),
            ));
        }
        if timers::handles(a, w) {
            Some(self.timers.read(
                &self.r,
                a,
                self.gates[gates::PIT_CLOCK].at(self.clocks.domain.at(now)),
            ))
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
        if access != Access::Write {
            hits.reads += 1;
        } else {
            hits.writes += 1;
        }
        if self.mode != Coverage::Compatibility {
            return Err(BusFault {
                address: a,
                width,
                access,
                kind,
            });
        }
        Ok(())
    }
    /// Instruction requests use the same array arbitration as CPU
    /// operands and DMA. The bus fault retains the actual request type.
    pub fn fetch_flash(&mut self, a: u32, now: u64) -> Result<u16, BusFault> {
        let bank = FlashBank::for_address(a).ok_or(BusFault {
            address: a,
            width: Width::Half,
            access: Access::Fetch,
            kind: FaultKind::Unmapped,
        })?;
        self.read_flash(bank, a, Width::Half, Access::Fetch, now)
            .map(|v| v as u16)
    }
    fn read_flash(
        &mut self,
        bank: FlashBank,
        a: u32,
        w: Width,
        access: Access,
        now: u64,
    ) -> Result<u32, BusFault> {
        if self.flash.active == Some(bank) {
            match self.flash.banks[bank as usize].check_read(&mut self.r, &mut self.irq, a, now) {
                Ok(()) => {}
                Err(FaultKind::TransferError) => {
                    self.register_fault(a, w, access, FaultKind::TransferError, now)?;
                    return Ok(0);
                }
                Err(kind) => {
                    return Err(BusFault {
                        address: a,
                        width: w,
                        access,
                        kind,
                    });
                }
            }
        }
        self.flash.peek(bank, a, w).ok_or(BusFault {
            address: a,
            width: w,
            access,
            kind: FaultKind::Unmapped,
        })
    }
    /// PXD10RM 30.4.4.1. The AHB aperture cannot receive a store in
    /// serial flash mode. This is a guest bus error, distinct from an
    /// unsupported flash command through the peripheral interface.
    pub fn graphics_write_error(
        &mut self,
        a: u32,
        w: Width,
        now: u64,
    ) -> Option<Result<(), BusFault>> {
        if !quadspi::active(&self.r)
            || !matches!(a,0x8000_0000..=0x80ff_ffff | 0x87ff_fffc..=0x87ff_ffff)
        {
            return None;
        }
        Some(self.register_fault(a, w, Access::Write, FaultKind::TransferError, now))
    }
    /// Admit one aligned graphics word. Byte-lane selection occurs on
    /// the board only after the serial data are available to this master.
    pub fn request_graphics(
        &mut self,
        master: GraphicsMaster,
        a: u32,
        w: Width,
        now: u64,
    ) -> Result<(), BusFault> {
        let fail = |kind| BusFault {
            address: a,
            width: w,
            access: Access::Read,
            kind,
        };
        if !(0x8000_0000..=0x80ff_ffff).contains(&a) {
            return Err(fail(FaultKind::Unmapped));
        }
        let hz = self.system_hz();
        let result = self.quad.request(
            &mut self.r,
            master,
            a,
            self.gates.quad().at(now),
            self.clocks.profile,
            hz,
        );
        self.quad.ahb.record(master, now, result);
        self.sync_spi(2, self.clocks.domain.at(now));
        match result {
            Ok(()) => Ok(()),
            Err(FaultKind::WaitState) => Err(fail(FaultKind::WaitState)),
            Err(kind) => self.register_fault(a, w, Access::Read, kind, now),
        }
    }
    pub fn read(&mut self, a: u32, w: Width, now: u64) -> Result<u32, BusFault> {
        self.read_scheduled(a, w, now).value
    }
    /// Like read(), with an indication to recalculate the next event.
    /// Keep each hint beside the operation that can change a deadline.
    /// The board does not need a second copy of this register map.
    pub fn read_scheduled(&mut self, a: u32, w: Width, now: u64) -> DeviceRead {
        let mut refresh_deadline = false;
        let value = self.read_device(a, w, now, &mut refresh_deadline);
        DeviceRead {
            value,
            refresh_deadline,
        }
    }

    fn read_device(
        &mut self,
        a: u32,
        w: Width,
        now: u64,
        refresh: &mut bool,
    ) -> Result<u32, BusFault> {
        if let Some(bank) = FlashBank::for_address(a) {
            *refresh = self.flash.active == Some(bank);
            return self.read_flash(bank, a, w, Access::Read, now);
        }
        if a == ecsm::MIR && w == Width::Byte {
            return Ok(self.r.read(a, w));
        }
        if w == Width::Word && FlashBank::register(a).is_some() {
            return Ok(self.r.word(a));
        }
        // [UNIMPLEMENTED BUS-03] No peripheral-specific three-strobe
        // access model yet. Never decompose one side effect into three.
        if w == Width::Three {
            Self::check(a, w, Access::Read)?;
            self.register_fault(a, w, Access::Read, FaultKind::UnsupportedRegister, now)?;
            return Ok(self.r.read(a, w));
        }
        if watchdog::Watchdog::contains(a) {
            return self.watchdog.read(a, w);
        }
        if w == Width::Word
            && let Some(reg) = flash::timing_register(a)
        {
            return Ok(self.r.word(reg));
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
            // Both result banks can withdraw a read-clear DMA request.
            *refresh = adc::data(a);
            let value = self.adc.read(&mut self.r, a);
            self.sync_adc_dma(self.clocks.domain.at(now));
            return Ok(value);
        }
        if timers::handles(a, w) {
            return Ok(self.timers.read(
                &self.r,
                a,
                self.gates[gates::PIT_CLOCK].at(self.clocks.domain.at(now)),
            ));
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
            return Ok(self.stepper.read(
                &self.r,
                a,
                self.gates[gates::GAUGE].at(self.clocks.domain.at(now)),
            ));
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
                *refresh = true;
                self.i2c[i].receive(&mut self.r, i, self.gates[gates::I2C[i]].at(at));
                self.sync_i2c(i, at);
            }
            return Ok(value);
        }
        if rtc::handles(a, w) {
            return Ok(self.rtc.read(&self.r, a, self.gates[gates::RTC].at(now)));
        }
        if can_sampler::handles(a, w)
            && (a == can_sampler::BASE || self.r.word(can_sampler::BASE) & 1 == 0)
        {
            return Ok(self.r.word(a));
        }
        if linflex::handles(a, w) || lcd::handles(a, w) {
            return Ok(self.r.read(a, w));
        }
        if let Some(i) = spi::index(a, w) {
            if a & 0x3fff == 56 {
                *refresh = true;
                let value = self.spi[i].pop(&mut self.r, i);
                self.sync_spi(i, self.clocks.domain.at(now));
                return Ok(value);
            }
            return Ok(self.r.read(a, w));
        }
        if quadspi::handles(a, w) {
            return Ok(self.quad.read(&self.r, a));
        }
        // [MODEL REG-01] Strict coverage is operation-specific. Storage
        // outside the known blocks is accessible only in compatibility.
        if !dcu::handles(a, w) {
            Self::check(a, w, Access::Read)?;
            self.register_fault(a, w, Access::Read, FaultKind::UnsupportedRegister, now)?;
        }
        Ok(self.r.read(a, w))
    }
    pub fn write(&mut self, a: u32, w: Width, v: u32, now: u64) -> Result<(), BusFault> {
        if let Some(bank) = FlashBank::for_address(a) {
            return match self.flash.banks[bank as usize].stage(&self.r, a, w, v) {
                Ok(()) => Ok(()),
                Err(kind) => self.register_fault(a, w, Access::Write, kind, now),
            };
        }
        if a == ecsm::MIR && w == Width::Byte {
            ecsm::clear(&mut self.r, &mut self.irq, v);
            return Ok(());
        }
        if w == Width::Word
            && let Some(bank) = FlashBank::register(a)
        {
            return match self.flash.write(bank, &mut self.r, a, v, now) {
                Ok(()) => Ok(()),
                Err(kind) => self.register_fault(a, w, Access::Write, kind, now),
            };
        }
        if w == Width::Three {
            Self::check(a, w, Access::Write)?;
            self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
            self.r.set(a, w, v);
            return Ok(());
        }
        // [ASSUMPTION MAP-01] Explicit alternate bus experiment. The
        // reference profile faults on absent eMIOS slots. Some firmware
        // initializes those and LIN1's unimplemented filter bank. Test
        // write acknowledgement without enabling general MMIO fallback.
        // Never selected by a guest PC, filename, value, or failed boot.
        if self.mode == Coverage::AssumeUnusedWrites
            && (self.emios.absent_register(a, w) || linflex::absent_filter(a, w))
        {
            self.assumed_writes
                .entry(a)
                .or_insert(Hits {
                    first_tick: now,
                    ..Hits::default()
                })
                .writes += 1;
            return Ok(());
        }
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
            if w == Width::Word
                && let Some(reg) = flash::timing_register(a)
                && flash::timing::set(&mut self.r, reg, v)
            {
                return Ok(());
            }
            if (gpio::SIUL..gpio::SIUL + 0x4000).contains(&a)
                && gpio::write(&mut self.r, &mut self.irq, a, w, v)
            {
                if matches!(a-gpio::SIUL,0x40..=0x149|0x500..=0x52b) {
                    self.emios.refresh_inputs(&self.r, &mut self.irq);
                    self.sync_emios_dma(now);
                }
                return Ok(());
            }
            if (wakeup::BASE..wakeup::BASE + 0x4000).contains(&a)
                && wakeup::write(&mut self.r, &mut self.irq, a, w, v)
            {
                for port in &mut self.can {
                    port.resample(&self.r, now);
                }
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
            && self.adc.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::ADC].at(self.clocks.domain.at(now)),
            )
        {
            self.sync_adc_dma(self.clocks.domain.at(now));
            return Ok(());
        }
        if timers::handles(a, w) {
            self.timers.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::PIT_CLOCK].at(self.clocks.domain.at(now)),
            );
            return Ok(());
        }
        if (emios::BASE..emios::END).contains(&a) {
            if let Err(kind) = self.emios.write(&mut self.irq, a, w, v, now) {
                self.register_fault(a, w, Access::Write, kind, now)?;
            }
            self.sync_emios_dma(now);
            if self.gates[gates::SOUND].enabled {
                self.sound.sample(&self.emios, now);
            }
            return Ok(());
        }
        if sgl::handles(a, w) {
            self.sound.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::SOUND].at(self.clocks.domain.at(now)),
            );
            if self.gates[gates::SOUND].enabled {
                self.sound.sample(&self.emios, now);
            }
            return Ok(());
        }
        if (flexcan::FIRST..flexcan::END).contains(&a) && flexcan::handles(a, w) {
            self.can[flexcan::index(a)].write(&mut self.r, &mut self.irq, a, w, v, now);
            if a & 0x3fff < 8 {
                self.sync_can_clocks(now)
            }
            return Ok(());
        }
        if stepper::handles(a, w) {
            self.stepper.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::GAUGE].at(self.clocks.domain.at(now)),
            );
            return Ok(());
        }
        if (motor::BASE..motor::BASE + 0x100).contains(&a) && motor::handles(a, w) {
            self.motors.write(
                &mut self.r,
                &mut self.irq,
                a,
                w,
                v,
                self.gates[gates::GAUGE].at(self.clocks.domain.at(now)),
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
            self.sync_emios_dma(now);
            return Ok(());
        }
        if let Some(i) = i2c::index(a, w) {
            let at = self.clocks.domain.at(now);
            if self.i2c[i].write(
                &mut self.r,
                i,
                a & 0x3fff,
                v,
                self.gates[gates::I2C[i]].at(at),
            ) {
                self.sync_i2c(i, at);
                return Ok(());
            }
        }
        if rtc::handles(a, w)
            && self.rtc.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::RTC].at(now),
                self.clocks.profile,
            )
        {
            return Ok(());
        }
        if can_sampler::handles(a, w) && self.sampler.write(&mut self.r, a, v) {
            return Ok(());
        }
        if linflex::handles(a, w) && linflex::write(&mut self.r, &mut self.irq, a, w, v) {
            return Ok(());
        }
        if lcd::handles(a, w)
            && self.lcd.write(
                &mut self.r,
                &mut self.irq,
                a,
                v,
                self.gates[gates::SEGMENT].at(self.clocks.domain.at(now)),
            )
        {
            return Ok(());
        }
        if let Some(i) = spi::index(a, w) {
            let sys = self.clocks.domain.at(now);
            if self.spi[i].write(&mut self.r, i, a, v, self.gates[gates::SPI[i]].at(sys)) {
                if a == quadspi::BASE {
                    self.quad.configure(&mut self.r, v);
                }
                self.sync_spi(i, sys);
            } else {
                self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
            }
            return Ok(());
        }
        if quadspi::handles(a, w) {
            let hz = self.system_hz();
            if self.quad.write(
                &mut self.r,
                a,
                v,
                self.gates.quad().at(now),
                self.clocks.profile,
                hz,
            ) {
                self.sync_spi(2, self.clocks.domain.at(now));
            } else {
                self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
            }
            return Ok(());
        }
        if dcu::handles(a, w) {
            self.display.write(&mut self.r, &mut self.irq, a, v, now);
            return Ok(());
        }
        Self::check(a, w, Access::Write)?;
        self.register_fault(a, w, Access::Write, FaultKind::UnsupportedRegister, now)?;
        self.r.set(a, w, v);
        Ok(())
    }
}
