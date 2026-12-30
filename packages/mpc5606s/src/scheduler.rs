//! Reference-time deadlines, clock changes, interrupt acceptance and
//! deterministic ordering of simultaneous events.
use super::*;
use can::Outcome;

impl Peripherals {
    pub fn deadline(&self) -> u64 {
        let g = &self.gates;
        if self.in_standby() {
            return self.can[0]
                .deadline()
                .min(self.can[1].deadline())
                .min(self.quad.chip_due())
                .min(g[gates::RTC].due(self.rtc.deadline()))
                .min(g[gates::SAMPLER].due(self.sampler.due));
        }
        let sys = self
            .stm
            .next()
            .min(if self.dma_wait.is_some() {
                u64::MAX
            } else {
                self.dma.next
            })
            .min(g[gates::PIT_CLOCK].due(self.timers.next()))
            .min(g[gates::GAUGE].due(self.motors.deadline().min(self.stepper.deadline())))
            .min(g[gates::SEGMENT].due(self.lcd.next))
            .min(g[gates::ADC].due(self.adc.due))
            .min(self.adc.fall_due)
            .min(g[gates::SOUND].due(self.sound.deadline()));
        let sys = self
            .spi
            .iter()
            .zip(gates::SPI)
            .fold(sys, |next, (port, i)| next.min(g[i].due(port.due)));
        let sys = self
            .i2c
            .iter()
            .zip(gates::I2C)
            .fold(sys, |next, (port, i)| next.min(g[i].due(port.due)));
        self.clocks
            .domain
            .time_of(sys)
            .min(self.emios.deadline())
            .min(self.clocks.deadline())
            .min(self.watchdog.deadline())
            .min(self.flash.due())
            .min(g[gates::RTC].due(self.rtc.deadline()))
            .min(g.quad().due(self.quad.due))
            .min(self.quad.chip_due())
            .min(g[gates::SAMPLER].due(self.sampler.due))
            .min(self.can[0].deadline())
            .min(self.can[1].deadline())
            .min(self.display.deadline())
    }
    fn latch_gates(&mut self, at: u64) {
        let sys = self.clocks.domain.at(at);
        self.gates.latch(&self.r, sys, at);
        self.sync_adc_dma(sys);
        self.dma
            .set_mux_clock(&mut self.r, self.gates[gates::MUX].enabled, sys);
        // Deassert or replay peripheral requests at the mux input.
        for n in 0..4 {
            self.sync_i2c(n, sys)
        }
        for n in 0..3 {
            self.sync_spi(n, sys)
        }
    }
    fn advance_links(&mut self, time: u64, traffic: &mut Vec<Traffic>) {
        for port in &mut self.can {
            port.advance(
                &mut self.r,
                &mut self.irq,
                time,
                traffic,
                &mut self.sampler,
                self.gates[gates::SAMPLER],
            );
        }
        self.sampler
            .advance(&mut self.r, self.gates[gates::SAMPLER].at(time));
    }
    pub fn hardware_vectors(&self) -> bool {
        interrupts::hardware_vectors(&self.r)
    }
    #[inline(always)]
    pub fn interrupt(&mut self) -> Option<u16> {
        self.irq.next(&mut self.r)
    }
    fn low_power(&mut self, time: u64, mut traffic: Vec<Traffic>) -> Tick {
        // [MODEL MODE-04] In PD0, enabled RTC and CAN sampler time
        // continue independently of the halted CPU. The external links
        // remain live even if neither FlexCAN controller has a clock.
        // [ASSUMPTION NOR-04] A completed serial command can leave
        // an external pulse running independently through standby.
        if self.quad.chip_due() <= time {
            self.quad.chip_tick(&mut self.r, time)
        }
        self.advance_links(time, &mut traffic);
        self.rtc
            .advance(&mut self.r, &mut self.irq, self.gates[gates::RTC].at(time));
        if self.wakeup_requested() && self.reset_requested.is_none() {
            self.reset_requested = Some(ResetCause::StandbyWake)
        }
        Self::report(traffic, false)
    }
    fn report(mut traffic: Vec<Traffic>, frame_due: bool) -> Tick {
        if traffic.len() > 1 {
            traffic.sort_by_key(|e| e.transfer.end)
        }
        let transmitted = traffic
            .iter()
            .filter(|e| e.channel == Channel::Can1 && e.outcome == Outcome::Sent)
            .map(|e| e.transfer.frame)
            .collect();
        Tick {
            frame_due,
            transmitted,
            traffic,
        }
    }
    // [MODEL ADC-11] Settle the timer outputs, the completing converter,
    // then external ADC input transitions at a common system boundary.
    // An earlier timer pulse cannot borrow a later DMA request.
    fn timers_and_adc(&mut self, sysclk: u64) {
        let pit = self.gates[gates::PIT_CLOCK];
        let adc = self.gates[gates::ADC];
        let listening = adc.enabled && self.adc.listens_to_pit(&self.r);
        loop {
            let rise = if listening {
                pit.due(self.timers.channel_deadline(adc::TRIGGER_TIMER))
            } else {
                u64::MAX
            };
            let conversion = adc.due(self.adc.due);
            let fall = self.adc.fall_due;
            let at = sysclk.min(rise).min(fall).min(conversion);
            if at == u64::MAX {
                break;
            }
            if pit.enabled && self.timers.next() <= pit.at(at) {
                for (n, pulse) in self
                    .timers
                    .advance(&mut self.r, &mut self.irq, pit.at(at))
                    .into_iter()
                    .enumerate()
                {
                    if pulse != u64::MAX {
                        self.dma.trigger(&mut self.r, n as u32, pit.due(pulse));
                    }
                }
            }
            // [MODEL ADC-04] A host advance can cross several ADC edges.
            // Arbitrate at completion, even when the first edge sampled.
            if at == conversion {
                self.adc.tick(&mut self.r, &mut self.irq);
                self.sync_adc_dma(at);
            }
            if at == fall {
                self.adc.trigger(
                    &mut self.r,
                    &mut self.irq,
                    false,
                    at,
                    adc.enabled.then(|| adc.at(at)),
                );
            }
            if at == rise {
                self.adc
                    .trigger(&mut self.r, &mut self.irq, true, at, Some(adc.at(at)));
            }
            if at == sysclk {
                break;
            }
        }
    }

    pub fn advance(&mut self, time: u64) -> Tick {
        if self.in_standby() {
            return self.low_power(time, Vec::new());
        }
        if self.flash.due() <= time {
            self.flash.advance(&mut self.r, time)
        }
        if self.watchdog.expired(time) {
            self.reset_requested = Some(ResetCause::WatchdogExpired)
        } else if self.watchdog.irq() {
            self.irq.raise(28)
        }
        // Settle both banks at each edge before sampling the mixer. A
        // complete pulse may be shorter than one guest instruction.
        let mut traffic = Vec::new();
        let mut frame_due = false;
        loop {
            let clock = self.clocks.deadline();
            let sound = self
                .clocks
                .domain
                .time_of(self.gates[gates::SOUND].due(self.sound.deadline()));
            let raster = self.display.deadline();
            let at = clock.min(self.emios.deadline()).min(sound).min(raster);
            if at > time || at == u64::MAX {
                break;
            }
            if at == raster {
                frame_due |= self.display.advance(&mut self.r, &mut self.irq, at);
            }
            if at == clock {
                // Settle wire, timer and converter edges under the old
                // clock policy. Otherwise a new gate can receive pulses
                // from before it opened. The transition wins an exact tie.
                if at != 0 {
                    self.timers_and_adc(self.clocks.domain.at(at - 1));
                    self.advance_links(at - 1, &mut traffic)
                }
                let before = self.clocks.transitions;
                let previous_hz = self.system_hz();
                if self.clock_phase() == ClockPhase::Suspending {
                    self.rtc
                        .advance(&mut self.r, &mut self.irq, self.gates[gates::RTC].at(at));
                }
                self.clocks.advance(&mut self.r, at);
                if before != self.clocks.transitions {
                    self.latch_gates(at)
                }
                if self.in_standby() {
                    self.display.clock(clocks::Clock::OFF, at);
                    self.motors.release();
                    // [ASSUMPTION DFLASH-04] A powered-down array
                    // cannot continue an in-flight operation.
                    self.flash.reset();
                    self.emios
                        .clocks(&mut self.irq, at, [clocks::Clock::OFF; 2], previous_hz);
                    self.sync_can_clocks(at);
                    return self.low_power(time, traffic);
                }
                self.sync_aux_clocks(at);
                self.sync_clock_irqs();
            }
            self.emios.advance(&mut self.irq, at);
            self.sync_emios_dma(at);
            if at == sound {
                self.sound.advance(
                    &mut self.r,
                    &mut self.irq,
                    self.gates[gates::SOUND].at(self.clocks.domain.at(at)),
                );
            }
            if self.gates[gates::SOUND].enabled {
                self.sound.sample(&self.emios, at)
            }
        }
        self.advance_links(time, &mut traffic);
        self.rtc
            .advance(&mut self.r, &mut self.irq, self.gates[gates::RTC].at(time));
        let sysclk = self.clocks.domain.at(time);
        let local = self.gates.quad().at(time);
        if self.quad.due <= local && self.quad.due != u64::MAX {
            self.quad.advance(&mut self.r, local, self.gates.quad());
            self.sync_spi(2, sysclk);
        }
        if self.quad.chip_due() <= time {
            self.quad.chip_tick(&mut self.r, time)
        }
        for (n, gate) in gates::SPI.into_iter().enumerate() {
            let local = self.gates[gate].at(sysclk);
            if self.spi[n].due <= local {
                self.spi[n].advance(&mut self.r, n, local);
                self.sync_spi(n, sysclk);
            }
        }
        for (i, gate) in gates::I2C.into_iter().enumerate() {
            let due = self.gates[gate].due(self.i2c[i].due);
            if due <= sysclk && due != u64::MAX {
                self.i2c[i].advance(&mut self.r, i);
                self.sync_i2c(i, due);
            }
        }
        self.timers_and_adc(sysclk);
        self.stm.advance(&mut self.r, &mut self.irq, sysclk);
        self.lcd.advance(
            &mut self.r,
            &mut self.irq,
            self.gates[gates::SEGMENT].at(sysclk),
        );
        let gauge = self.gates[gates::GAUGE].at(sysclk);
        self.stepper.advance(&mut self.r, &mut self.irq, gauge);
        self.motors.advance(&mut self.r, &mut self.irq, gauge);
        Self::report(traffic, frame_due)
    }
}
