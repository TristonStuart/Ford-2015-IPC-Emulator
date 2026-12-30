//! Reference-time deadlines, clock changes, interrupt acceptance and
//! deterministic ordering of simultaneous events.
use super::*;
use can::Outcome;

impl Peripherals {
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
                    .min(self.spi.iter().map(|s| s.due).min().unwrap())
                    .min(self.lcd.next)
                    .min(self.i2c.iter().map(|s| s.due).min().unwrap())
                    .min(self.motors.deadline()),
            )
            .min(self.clocks.domain.time_of(self.sound.deadline()))
            .min(self.emios.deadline())
            .min(self.clocks.deadline())
            .min(self.watchdog.deadline())
            .min(self.rtc.deadline())
            .min(self.quad.due)
            .min(self.sampler.due)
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
        let mut frame_due = false;
        loop {
            let clock = self.clocks.deadline();
            let sound = self.clocks.domain.time_of(self.sound.deadline());
            let raster = self.display.deadline();
            let at = clock.min(self.emios.deadline()).min(sound).min(raster);
            if at > time || at == u64::MAX {
                break;
            }
            if at == raster {
                frame_due |= self.display.advance(&mut self.r, &mut self.irq, at);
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
            port.advance(
                &mut self.r,
                &mut self.irq,
                time,
                &mut traffic,
                &mut self.sampler,
            );
        }
        self.sampler.advance(&mut self.r, time);
        self.rtc.advance(&mut self.r, &mut self.irq, time);
        if traffic.len() > 1 {
            traffic.sort_by_key(|e| e.transfer.end);
        }
        let transmitted = traffic
            .iter()
            .filter(|e| e.channel == Channel::Can1 && e.outcome == Outcome::Sent)
            .map(|e| e.transfer.frame)
            .collect();
        let sysclk = self.clocks.domain.at(time);
        self.quad.advance(&mut self.r, &mut self.irq, time);
        for n in 0..3 {
            if self.spi[n].due <= sysclk {
                self.spi[n].advance(&mut self.r, n, sysclk);
                self.sync_spi(n, sysclk);
            }
        }
        for i in 0..4 {
            let at = self.i2c[i].due;
            if at <= sysclk && at != u64::MAX {
                self.i2c[i].advance(&mut self.r, i);
                self.sync_i2c(i, at);
            }
        }
        self.timers.advance(&mut self.r, &mut self.irq, sysclk);
        self.stm.advance(&mut self.r, &mut self.irq, sysclk);
        self.lcd.advance(&mut self.r, &mut self.irq, sysclk);
        self.adc.advance(&mut self.r, &mut self.irq, sysclk);
        self.stepper.advance(&mut self.r, &mut self.irq, sysclk);
        self.motors.advance(&mut self.r, &mut self.irq, sysclk);
        Tick {
            frame_due,
            transmitted,
            traffic,
        }
    }
}
