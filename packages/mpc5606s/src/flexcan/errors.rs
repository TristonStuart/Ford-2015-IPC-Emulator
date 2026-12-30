//! FlexCAN ECR and ESR. PXD10RM §§18.3.4.7–8 and 18.4.10.
//! Error causes clear on a guest status read. Interrupt flags persist
//! until acknowledged by a write. Passive observation never clears them.
use super::*;
const ECR: u32 = 28;
const ESR: u32 = 32;
const WRN_EN: u32 = 1 << 21;
const TX_WARNING: u32 = 1 << 17;
const RX_WARNING: u32 = 1 << 16;
const ACK_ERR: u32 = 1 << 13;
const BIT0_ERR: u32 = 1 << 14;
const BUS_OFF: u32 = 1 << 5;
const TX_WRN: u32 = 1 << 9;
const RX_WRN: u32 = 1 << 8;
const IDLE: u32 = 1 << 7;
const TXRX: u32 = 1 << 6;
const PASSIVE: u32 = 1 << 4;
const BOFF_INT: u32 = 4;
const ERR_INT: u32 = 2;
const LOM: u32 = 8;
const LPB: u32 = 1 << 12;

#[derive(Clone, Copy)]
pub(super) struct Link {
    /// Host environment, independent of guest filter and module state.
    pub ack: bool,
    pub error_tick: u64,
    pub tx_fault: bool,
    pub suspend_until: u64,
    pub interrupted: bool,
}
impl Default for Link {
    fn default() -> Self {
        Self {
            ack: true,
            error_tick: NEVER,
            tx_fault: false,
            suspend_until: 0,
            interrupted: false,
        }
    }
}
impl Port {
    pub(super) fn passive(&self, r: &Registers) -> bool {
        r.word(self.base + ESR) & PASSIVE != 0
    }
    pub(super) fn ack_for_local(&self, r: &Registers) -> Acknowledgement {
        if r.word(self.base + 4) & LPB != 0 {
            Acknowledgement::Dominant
        } else if self.link.tx_fault {
            Acknowledgement::ControlBitError {
                passive: self.passive(r),
            }
        } else if self.link.ack && self.wire.rate() == self.timer.rate {
            Acknowledgement::Dominant
        } else if self.passive(r) {
            Acknowledgement::MissingPassive
        } else {
            Acknowledgement::MissingActive
        }
    }
    pub(super) fn status_read(&self, r: &mut Registers, a: u32, w: Width) -> u32 {
        let v = r.read(a, w);
        let esr = self.base + ESR;
        r.put(esr, r.word(esr) & !0xfc00);
        v
    }
    pub(super) fn acknowledge_errors(&self, r: &mut Registers, irq: &mut Interrupts, bits: u32) {
        let esr = self.base + ESR;
        r.put(
            esr,
            r.word(esr) & !(bits & (TX_WARNING | RX_WARNING | BOFF_INT | ERR_INT)),
        );
        self.sync_error_interrupts(r, irq)
    }
    fn sync_error_interrupts(&self, r: &Registers, irq: &mut Interrupts) {
        let ctrl = r.word(self.base + 4);
        let flags = r.word(self.base + ESR);
        let vector = if self.channel == Channel::Can0 {
            65
        } else {
            85
        };
        let error = flags & ERR_INT != 0 && ctrl & (1 << 14) != 0;
        let warning = flags & TX_WARNING != 0 && ctrl & (1 << 11) != 0
            || flags & RX_WARNING != 0 && ctrl & (1 << 10) != 0
            || flags & BOFF_INT != 0 && ctrl & (1 << 15) != 0;
        for (n, enabled) in [(vector, error), (vector + 1, warning)] {
            if enabled { irq.raise(n) } else { irq.clear(n) }
        }
    }
    pub(super) fn sync_errors(&self, r: &mut Registers, irq: &mut Interrupts) {
        let counters = r.word(self.base + ECR);
        let tx = counters & 255;
        let rx = counters >> 8 & 255;
        let esr = self.base + ESR;
        let old = r.word(esr);
        let mut flags = old & !(TX_WRN | RX_WRN | PASSIVE | BUS_OFF | TXRX | IDLE);
        if self.recovery.is_some() {
            // ECR.TX counts completed idle sequences in this state.
            // Those sequences are not new transmit errors.
            flags |= BUS_OFF;
        } else {
            if tx >= 96 {
                flags |= TX_WRN
            }
            if rx >= 96 {
                flags |= RX_WRN
            }
            if tx >= 128 || rx >= 128 || r.word(self.base + 4) & LOM != 0 {
                flags |= PASSIVE
            }
        }
        if r.word(self.base) & WRN_EN == 0 {
            flags &= !(TX_WARNING | RX_WARNING)
        } else {
            if flags & !old & TX_WRN != 0 {
                flags |= TX_WARNING
            }
            if flags & !old & RX_WRN != 0 {
                flags |= RX_WARNING
            }
        }
        if self.recovery.is_none() && r.word(self.base) & NOT_READY == 0 {
            match self.wire.active().map(|attempt| attempt.sender) {
                Some(Sender::Controller(_)) => flags |= TXRX,
                None => flags |= IDLE,
                _ => {}
            }
        }
        r.put(esr, flags);
        self.sync_error_interrupts(r, irq);
    }
    pub(super) fn transmit_failure(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        self.link.error_tick = NEVER;
        let Some(attempt) = self.wire.active() else {
            return;
        };
        if self.link.interrupted || !self.running(r) {
            return;
        }
        let (cause, increment) = match attempt.ack {
            Acknowledgement::Dominant => return,
            Acknowledgement::ControlBitError { .. } => {
                self.stats.history.bit_errors += 1;
                (BIT0_ERR, true)
            }
            Acknowledgement::MissingActive | Acknowledgement::MissingPassive => {
                self.stats.ack_errors += 1;
                // The passive ACK exception applies only if no dominant
                // level was detected during the passive error flag.
                (ACK_ERR, attempt.ack == Acknowledgement::MissingActive)
            }
        };
        let esr = self.base + ESR;
        let ecr = self.base + ECR;
        r.put(esr, r.word(esr) | cause | ERR_INT);
        if increment {
            let count = r.word(ecr);
            if (count & 255) + 8 > 255 {
                self.stats.history.entries += 1;
                self.stats.history.last_entry = Some(now);
                r.put(esr, r.word(esr) | BOFF_INT);
                r.put(ecr, count & 0xff00);
                self.recovery = Some(Box::new(recovery::Recovery::new(
                    attempt,
                    now,
                    self.timer.rate,
                    r.word(self.base + 4),
                )));
            } else {
                r.put(ecr, count + 8);
            }
        }
        self.sync_errors(r, irq);
    }
    pub(super) fn recovery_sample(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) {
        let state = self.recovery.as_mut().expect("scheduled recovery sample");
        let ecr = self.base + ECR;
        if state.sample(self.wire.active()) {
            self.recovery = None;
            self.stats.history.recovered += 1;
            self.stats.history.last_exit = Some(now);
            r.put(ecr, 0);
            self.sync_errors(r, irq);
            if self.pending_tx != 0 {
                self.request(now)
            }
        } else {
            r.put(ecr, r.word(ecr) & 0xff00 | u32::from(state.groups));
        }
    }
    pub(super) fn success(&self, r: &mut Registers, transmitting: bool) {
        let ecr = self.base + ECR;
        let count = r.word(ecr);
        if transmitting {
            if count & 255 != 0 {
                r.put(ecr, count - 1)
            }
        } else if count >> 8 != 0 {
            // [ASSUMPTION CAN-08] Choose 127 from the specified
            // 119..127 recovery interval after passive reception.
            r.put(ecr, count & 255 | ((count >> 8) - 1).min(127) << 8);
        }
    }
    pub(super) fn attempt_started(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        tx: Transmission,
    ) {
        self.link.interrupted = !self.running(r);
        if let Some(state) = &mut self.recovery {
            state.observe(tx)
        }
        self.link.error_tick = tx.error_time(REFERENCE_HZ).unwrap_or(NEVER);
        self.sync_errors(r, irq)
    }
    pub(super) fn attempt_finished(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        tx: Transmission,
    ) {
        self.sync_errors(r, irq);
        if matches!(tx.sender, Sender::Controller(_)) && self.passive(r) {
            // Only this transmitter owes the eight extra recessive bits.
            // Other queued nodes can start immediately after intermission.
            self.link.suspend_until = self
                .wire
                .next_idle()
                .saturating_add((8 * REFERENCE_HZ).div_ceil(u64::from(tx.rate)));
        }
    }
}
