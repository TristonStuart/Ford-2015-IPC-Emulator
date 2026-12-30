//! ADC0 sequencing, in gated system-clock periods. PXD10RM §§5.3.1–5.3.9.
//! The MCR start bits carry pending requests. The two live masks carry
//! work already accepted, including a suspended normal conversion.
use super::*;

impl Adc {
    fn divider(r: &Registers) -> u64 {
        if r.word(BASE) & DIRECT == 0 { 2 } else { 1 }
    }

    pub(super) fn control(&mut self, r: &mut Registers, value: u32, now: u64) -> bool {
        let valid = OVERWRITE
            | LEFT
            | SCAN
            | LEVEL
            | TRIGGER
            | HIGH
            | START
            | JSTART
            | DIRECT
            | ABORT_CHAIN
            | ABORT
            | AUTO_CLOCK
            | POWER_DOWN;
        let old = r.word(BASE);
        if value & !valid != 0 || value & (START | JSTART) != 0 && (old | value) & POWER_DOWN != 0 {
            return false;
        }
        let mut control = value & !(ABORT_CHAIN | ABORT);
        if old & POWER_DOWN == 0 {
            control = (control & !DIRECT) | (old & DIRECT);
        }
        // A second request can wait behind the current injection. Clearing
        // JSTART cannot cancel an accepted start. Abort commands are pulses.
        if control & POWER_DOWN == 0 {
            control |= old & JSTART;
        }
        if control & (TRIGGER | LEVEL) == TRIGGER {
            // PXD10RM §5.3.1.3. Edge-triggered scan is sustained by
            // MODE, not NSTART. Software cannot force the initial edge.
            control &= !START;
        }
        if control & (SCAN | TRIGGER | LEVEL | POWER_DOWN) != (SCAN | TRIGGER) {
            self.edge_scan = false;
        }
        if control & TRIGGER == 0 {
            self.fall_due = u64::MAX;
        }
        r.put(BASE, control);
        if value & ABORT_CHAIN != 0 && self.active() != 0 {
            self.abort_chain(r, now);
        } else if value & ABORT != 0 && self.active() != 0 {
            if self.injected != 0 {
                r.put(MSR, r.word(MSR) | JABORT);
            }
            self.finish_channel(r, now);
        } else if control & POWER_DOWN != 0 {
            if self.active() == 0 {
                self.idle(r);
            }
        } else if old & POWER_DOWN != 0 && self.active() == 0 && r.word(EXIT_DELAY) != 0 {
            // [MODEL ADC-06] PDED counts ADC periods. A software start
            // while the converter is waking waits for this same deadline.
            self.phase = Phase::PowerUp;
            self.due = now.saturating_add(u64::from(r.word(EXIT_DELAY)) * Self::divider(r));
            self.status(r, 2);
        } else if !matches!(self.phase, Phase::PowerUp) {
            // A mask without any channels completes immediately, leaving
            // an in-flight normal sample undisturbed.
            if self.active() == 0 || self.take_injection(r) {
                self.dispatch(r, now);
            }
        }
        true
    }

    fn active(&self) -> u64 {
        if self.injected != 0 {
            self.injected
        } else {
            self.normal
        }
    }

    fn status(&self, r: &mut Registers, phase: u32) {
        let mut status = (r.word(MSR) & JABORT) | (r.word(BASE) & AUTO_CLOCK) | phase;
        if self.normal != 0 {
            status |= START;
        }
        if self.injected != 0 {
            status |= JSTART;
        }
        if self.active() != 0 {
            status |= (32 + self.active().trailing_zeros()) << 9;
        }
        r.put(MSR, status)
    }
    fn idle(&mut self, r: &mut Registers) {
        self.phase = Phase::Idle;
        self.due = u64::MAX;
        self.status(r, r.word(BASE) & POWER_DOWN);
    }

    // [MODEL ADC-07] The injected mask takes precedence. The channel
    // that lost its sample is restarted in full after the last injection.
    fn take_injection(&mut self, r: &mut Registers) -> bool {
        if self.injected != 0 || r.word(BASE) & JSTART == 0 {
            return false;
        }
        r.put(BASE, r.word(BASE) & !JSTART);
        r.put(MSR, r.word(MSR) & !JABORT);
        self.injected = channels(r, INJECTED);
        if self.injected == 0 {
            r.put(ISR, r.word(ISR) | JECH);
        }
        self.injected != 0
    }

    pub(crate) fn listens_to_pit(&self, r: &Registers) -> bool {
        r.word(BASE) & (POWER_DOWN | TRIGGER) == TRIGGER
    }

    // [MODEL ADC-11] The selected PIT produces one high SYSCLK period.
    // Busy and powered-down edges are lost. Level requests are tested
    // on both transitions and when the converter becomes ready again.
    pub(crate) fn trigger(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        high: bool,
        sys: u64,
        local: Option<u64>,
    ) {
        self.fall_due = if high {
            sys.saturating_add(1)
        } else {
            u64::MAX
        };
        let Some(now) = local else { return };
        if !self.listens_to_pit(r) || !matches!(self.phase, Phase::Idle) {
            return;
        }
        let mcr = r.word(BASE);
        if (mcr & HIGH != 0) == high {
            self.edge_scan = mcr & LEVEL == 0;
            self.dispatch(r, now);
            sync(r, irq);
        }
    }

    fn normal_requested(&self, control: u32) -> bool {
        if control & TRIGGER == 0 {
            control & START != 0
        } else if control & LEVEL == 0 {
            self.edge_scan
        } else {
            control & START != 0 && (control & HIGH != 0) == (self.fall_due != u64::MAX)
        }
    }

    fn dispatch(&mut self, r: &mut Registers, now: u64) {
        self.take_injection(r);
        let mcr = r.word(BASE);
        if self.active() == 0 && mcr & POWER_DOWN == 0 && self.normal_requested(mcr) {
            self.normal = channels(r, CHANNELS);
            if self.normal == 0 {
                r.put(ISR, r.word(ISR) | ECH);
            }
            if self.normal == 0 || mcr & SCAN == 0 {
                self.edge_scan = false;
                r.put(BASE, mcr & !START);
            }
        }
        if self.active() == 0 {
            self.idle(r)
        } else if self.active().trailing_zeros() >= 32 && r.word(DECODE_DELAY) != 0 {
            // [ASSUMPTION ADC-08] CDR64..71 are individual external
            // results. Allow settling on every selection, including the
            // first. DSD counts system periods before sampling begins.
            self.phase = Phase::Decode;
            self.due = now.saturating_add(u64::from(r.word(DECODE_DELAY)));
            self.status(r, 2);
        } else {
            self.sample(r, now)
        }
    }

    fn sample(&mut self, r: &mut Registers, now: u64) {
        // [ASSUMPTION ADC-02] Ascending channel order, ideal 10-bit
        // sampling at the end of the aperture. Peripheral clock = SYSCLK.
        let external = self.active().trailing_zeros() >= 32;
        let timing = r.word(TIMING + if external { 4 } else { 0 });
        let divider = Self::divider(r);
        let aperture = u64::from(timing & 255).max(3);
        let delay = if aperture <= 6 { 1 } else { 2 };
        let sample = ((2 * aperture - delay) * divider).div_ceil(2);
        let total = (aperture + 10 * u64::from((timing >> 9) & 3).max(1)) * divider;
        self.phase = Phase::Sampling {
            evaluation: total - sample,
        };
        self.due = now.saturating_add(sample);
        self.status(r, 4);
    }

    // [MODEL ADC-09] Apply the nominal abort rules in §5.3.1.5. When
    // injection interrupted a normal chain, a chain abort drops both.
    // No aborted sample can latch data, a threshold event or a DMA request.
    fn abort_chain(&mut self, r: &mut Registers, now: u64) {
        let mcr = r.word(BASE);
        if self.injected != 0 {
            r.put(MSR, r.word(MSR) | JABORT);
            r.put(ISR, r.word(ISR) | JECH);
            r.put(BASE, mcr & !(JSTART | START));
            self.edge_scan = false;
        } else if mcr & SCAN == 0 {
            r.put(BASE, mcr & !START);
        }
        if self.normal != 0 {
            r.put(ISR, r.word(ISR) | ECH);
        }
        self.injected = 0;
        self.normal = 0;
        self.dispatch(r, now);
    }

    fn finish_channel(&mut self, r: &mut Registers, now: u64) {
        let (mask, flag) = if self.injected != 0 {
            (&mut self.injected, JECH)
        } else {
            (&mut self.normal, ECH)
        };
        *mask &= *mask - 1;
        if *mask == 0 {
            r.put(ISR, r.word(ISR) | flag);
        }
        self.dispatch(r, now)
    }

    fn result(&mut self, r: &mut Registers, index: u32, sample: u32) {
        compare_thresholds(r, 32 + index, sample);
        let mcr = r.word(BASE);
        let addr = DATA + 4 * index;
        let unread = r.word(addr) & VALID != 0;
        if !unread || mcr & OVERWRITE != 0 {
            let result = if mcr & LEFT != 0 { sample << 6 } else { sample };
            let mode = if self.injected != 0 {
                RESULT_INJECTED
            } else {
                0
            };
            r.put(addr, VALID | mode | result | if unread { OVERW } else { 0 });
        }
        let pending = PENDING + 4 * (index / 32);
        r.put(pending, r.word(pending) | (1 << (index % 32)));
        if r.word(DMAE) & 1 != 0 {
            self.dma |= channels(r, DMAR1) & (1 << index);
        }
        r.put(
            ISR,
            r.word(ISR) | if self.injected != 0 { JEOC } else { EOC },
        );
    }

    pub(crate) fn tick(&mut self, r: &mut Registers, irq: &mut Interrupts) {
        let at = self.due;
        let index = self.active().trailing_zeros();
        match self.phase {
            Phase::Idle => unreachable!("idle ADC has no scheduled edge"),
            Phase::PowerUp => {
                self.dispatch(r, at);
                sync(r, irq);
            }
            Phase::Decode => self.sample(r, at),
            Phase::Sampling { evaluation } => {
                self.phase = Phase::Evaluating {
                    sample: self.inputs[index as usize].into(),
                };
                self.due = at.saturating_add(evaluation);
                self.status(r, 6);
            }
            Phase::Evaluating { sample } => {
                self.result(r, index, sample);
                self.finish_channel(r, at);
                sync(r, irq);
            }
        }
    }
}
