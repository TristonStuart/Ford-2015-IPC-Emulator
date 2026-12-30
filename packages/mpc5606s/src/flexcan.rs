//! Two independent FlexCAN engines, PXD10RM chapter 18. The controller
//! owns masks, mailboxes and interrupt state. The wire owns arbitration
//! between nodes, bit stuffing, serialization and intermission.
mod errors;
mod fifo;
mod mailbox;
mod recovery;
mod timing;
use crate::{REFERENCE_HZ, interrupts::Interrupts, registers::Registers};
use can::{Acknowledgement, Channel, Frame, Node, Outcome, Sender, Traffic, Transmission, Wire};
use e200::Width;

pub(super) const FIRST: u32 = 0xfffc0000;
pub(super) const END: u32 = FIRST + 0x8000;
const MDIS: u32 = 1 << 31;
const FREEZE: u32 = 1 << 30;
const FIFO: u32 = 1 << 29;
const HALT: u32 = 1 << 28;
const NOT_READY: u32 = 1 << 27;
const RESET: u32 = 1 << 25;
const FREEZE_ACK: u32 = 1 << 24;
const LOW_POWER: u32 = 1 << 20;
const NO_SELF: u32 = 1 << 17;
const BCC: u32 = 1 << 16;
const NEVER: u64 = u64::MAX;

pub(super) fn index(a: u32) -> usize {
    ((a - FIRST) >> 14) as usize
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    (a & 3) + w as u32 <= 4 && matches!(a&0x3fff,0..=11|0x10..=0x33|0x80..=0x47f|0x880..=0x97f)
}
pub(super) fn initialize(r: &mut Registers) {
    for b in [FIRST, FIRST + 0x4000] {
        // [ASSUMPTION CAN-05] Both modules start disabled. Individual mask
        // and mailbox RAM use a reproducible zero fill on cold power-up.
        r.put(b, 0xd890000f);
        for offset in [16, 20, 24] {
            r.put(b + offset, u32::MAX);
        }
    }
}

/// Host observations survive a controller or MCU reset. This preserves
/// a short bus-off episode even when guest code resets the controller
/// before the next display refresh. Checkpoints restore the counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BusOffHistory {
    pub bit_errors: u64,
    pub entries: u64,
    pub recovered: u64,
    pub soft_resets: u64,
    pub mcu_resets: u64,
    pub last_entry: Option<u64>,
    pub last_exit: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Statistics {
    pub rate: u32,
    pub wire_rate: u32,
    pub received: u64,
    pub transmitted: u64,
    pub overruns: u64,
    pub filtered: u64,
    pub timing_errors: u64,
    pub fifo_overflows: u64,
    pub ack_errors: u64,
    pub tx_fault: bool,
    pub bus_off: bool,
    pub history: BusOffHistory,
    pub manual_recovery: bool,
    pub recovery_sequences: u8,
    pub peer_ack: bool,
    pub logged: usize,
    pub released: usize,
    pub tx_error_count: u8,
    pub rx_error_count: u8,
}
#[derive(Clone)]
pub(super) struct Port {
    channel: Channel,
    base: u32,
    wire: Wire,
    receiver: crate::wakeup::Receiver,
    link: errors::Link,
    recovery: Option<Box<recovery::Recovery>>,
    fifo: fifo::ReceiveQueue,
    start: u64,
    timer: timing::Timer,
    pending_tx: u64,
    serviced: u64,
    locked: Option<u32>,
    waiting: Option<mailbox::Waiting>,
    last_match: Option<u8>,
    last_rx_tick: u64,
    stamp: u16,
    stats: Statistics,
}
impl Port {
    pub fn new(channel: Channel) -> Self {
        Self {
            channel,
            base: FIRST + 0x4000 * channel as u32,
            fifo: Default::default(),
            link: Default::default(),
            recovery: None,
            wire: Wire::new(REFERENCE_HZ, 500_000),
            receiver: Default::default(),
            start: NEVER,
            timer: Default::default(),
            pending_tx: 0,
            serviced: 0,
            locked: None,
            waiting: None,
            last_match: None,
            last_rx_tick: 0,
            stamp: 0,
            stats: Default::default(),
        }
    }
    #[inline]
    pub fn bus_off_history(&self) -> &BusOffHistory {
        &self.stats.history
    }
    pub fn stats(&self, r: &Registers) -> Statistics {
        let ecr = r.word(self.base + 28);
        Statistics {
            rate: self.timer.rate,
            wire_rate: self.wire.rate(),
            peer_ack: self.link.ack,
            tx_fault: self.link.tx_fault,
            bus_off: self.recovery.is_some(),
            manual_recovery: self.recovery.as_ref().is_some_and(|s| s.manual),
            recovery_sequences: self.recovery.as_ref().map_or(0, |state| state.groups),
            logged: self.wire.playback().total(),
            released: self.wire.playback().released(),
            tx_error_count: ecr as u8,
            rx_error_count: (ecr >> 8) as u8,
            ..self.stats
        }
    }
    pub fn peer_ack(&mut self, present: bool) {
        self.link.ack = present
    }
    pub fn tx_fault(&mut self, enabled: bool) {
        self.link.tx_fault = enabled;
    }
    pub fn set_playback(&mut self, playback: can::Playback) {
        self.wire.set_playback(playback)
    }
    pub fn restore_wire(&mut self, mut old: Self, now: u64) {
        old.wire.controller_reset(now);
        self.wire = old.wire;
        self.receiver = old.receiver;
        self.link.ack = old.link.ack;
        self.link.tx_fault = old.link.tx_fault;
        self.stats.history = old.stats.history;
        if old.recovery.is_some() {
            self.stats.history.mcu_resets += 1;
            self.stats.history.last_exit = Some(now);
        }
        self.link.interrupted = self.wire.active().is_some();
        if self.wire.pending() != 0 {
            self.request(now)
        }
    }
    pub fn wake_route(&mut self, pin: Option<u8>) -> bool {
        self.receiver.route(self.channel, pin)
    }
    pub fn resample(&mut self, r: &Registers, now: u64) {
        self.receiver.schedule(r, self.wire.active(), Some(now));
    }
    pub fn set_rate(&mut self, hz: u32) -> bool {
        self.wire.set_rate(hz)
    }
    fn running(&self, r: &Registers) -> bool {
        let mode = r.word(self.base);
        self.recovery.is_none()
            && self.timer.rate != 0
            && mode & NOT_READY == 0
            && (mode & FIFO == 0 || mode & 63 >= 7)
    }
    pub fn inject(&mut self, r: &mut Registers, irq: &mut Interrupts, f: Frame, now: u64) -> bool {
        self.last_rx_tick = now;
        if self.running(r) {
            self.success(r, false);
            self.sync_errors(r, irq)
        }
        let result = self.accept(r, irq, f, self.timer.at(now));
        self.record(result);
        matches!(
            result,
            Outcome::Received | Outcome::Overrun | Outcome::Deferred | Outcome::ResponseQueued
        )
    }
    pub fn enqueue(&mut self, sender: Node, f: Frame, now: u64) {
        self.wire.queue(sender, f);
        self.request(now);
    }
    fn request(&mut self, now: u64) {
        // [MODEL CAN-03] One reference tick gathers simultaneous contenders.
        // A missing peer affects the local transmitter only. Remote
        // virtual nodes are still independent ideal message sources.
        self.start = self
            .start
            .min(now.saturating_add(1).max(self.wire.next_idle()));
    }
    pub fn deadline(&self) -> u64 {
        let wire = self.wire.active().map_or_else(
            || self.start.min(self.wire.next_release()),
            |tx| {
                tx.end
                    .min(self.link.error_tick)
                    .min(self.receiver.deadline())
            },
        );
        wire.min(self.recovery.as_ref().map_or(NEVER, |s| s.due))
    }
    fn flag(&self, r: &mut Registers, irq: &mut Interrupts, i: u32) {
        let flags = self.base + if i < 32 { 48 } else { 44 };
        r.put(flags, r.word(flags) | (1 << (i & 31)));
        self.sync_irq(r, irq);
    }
    fn sync_irq(&self, r: &Registers, irq: &mut Interrupts) {
        let b = self.base;
        let lo = r.word(b + 48) & r.word(b + 40);
        let hi = r.word(b + 44) & r.word(b + 36);
        let start = if self.channel == Channel::Can0 {
            68
        } else {
            88
        };
        for (i, asserted) in [
            lo & 15,
            lo & 0xf0,
            lo & 0xf00,
            lo & 0xf000,
            lo & 0xffff0000,
            hi,
        ]
        .into_iter()
        .enumerate()
        {
            let vector = start + i as u16;
            if asserted != 0 {
                irq.raise(vector)
            } else {
                irq.clear(vector)
            }
        }
    }
    pub fn timer_value(&self, a: u32, w: Width, now: u64) -> u32 {
        (u32::from(self.timer.at(now)) >> (8 * (4 - (a & 3) - w as u32))) & w.mask()
    }
    pub fn read(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        now: u64,
    ) -> u32 {
        let offset = a - self.base;
        if (32..36).contains(&offset) {
            return self.status_read(r, a, w);
        }
        if (8..12).contains(&offset) {
            self.unlock(r, irq);
            return self.timer_value(a, w, now);
        }
        if (128..0x480).contains(&offset)
            && a & 15 < 4
            && (offset >= 0x100 || r.word(self.base) & FIFO == 0)
        {
            self.lock(r, irq, (offset - 128) / 16);
        }
        r.read(a, w)
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        w: Width,
        v: u32,
        now: u64,
    ) {
        let p = a & !3;
        let shift = 8 * (4 - (a & 3) - w as u32);
        let bits = (v & w.mask()) << shift;
        let mask = w.mask() << shift;
        let old = r.word(p);
        let next = (old & !mask) | bits;
        match p - self.base {
            0 => {
                // [MODEL CAN-02] Freeze, module disable and soft reset
                // acknowledge synchronously, without clock crossing delay.
                let mut ctl = next & 0xf0a7_333f;
                if bits & RESET != 0 {
                    ctl = (ctl & MDIS) | 0x5080_000f;
                    self.pending_tx = 0;
                    self.link.error_tick = NEVER;
                    if self.recovery.take().is_some() {
                        // This is a guest FlexCAN soft reset while off.
                        // Never credit it to the idle-sequence counter.
                        self.stats.history.soft_resets += 1;
                        self.stats.history.last_exit = Some(now);
                    }
                    self.link.suspend_until = 0;
                    self.locked = None;
                    self.waiting = None;
                    self.serviced = 0;
                    self.timer.set(0, now);
                    for off in [8, 28, 32, 36, 40, 44, 48] {
                        r.put(p + off, 0);
                    }
                    self.sync_irq(r, irq);
                }
                if ctl & MDIS != 0 {
                    ctl |= NOT_READY | LOW_POWER
                } else if ctl & (FREEZE | HALT) == (FREEZE | HALT) {
                    ctl |= NOT_READY | FREEZE_ACK
                }
                if (old ^ ctl) & FIFO != 0 {
                    self.reassign_fifo(r, irq)
                }
                r.put(p, ctl);
                self.sync_errors(r, irq);
            }
            4 => {
                r.put(p, next & 0xffff_fcff);
                if let Some(state) = &mut self.recovery {
                    state.control(now, next);
                }
                self.sync_errors(r, irq)
            }
            8 => {
                let value = (u32::from(self.timer.at(now)) & !mask) | bits;
                self.timer.set(value as u16, now);
                r.put(p, value & 65535);
            }
            28 => {
                if r.word(self.base) & FREEZE_ACK != 0 && self.recovery.is_none() {
                    r.put(p, next & 65535);
                    self.sync_errors(r, irq)
                }
            }
            32 => self.acknowledge_errors(r, irq, bits),
            36 | 40 => {
                r.put(p, next);
                self.sync_irq(r, irq);
            }
            44 | 48 => {
                r.put(p, old & !bits);
                if p == self.base + 48
                    && r.word(self.base) & FIFO != 0
                    && old & bits & fifo::AVAILABLE != 0
                {
                    self.pop_fifo(r, irq)
                }
                self.sync_irq(r, irq);
            }
            offset @ 128..=0x47f => {
                r.put(p, next);
                if a & 15 == 0 && (offset >= 0x100 || r.word(self.base) & FIFO == 0) {
                    self.control_written(r, irq, (offset - 128) / 16, now);
                }
            }
            _ => r.put(p, next),
        }
    }
    fn record(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Received | Outcome::Deferred | Outcome::ResponseQueued => {
                self.stats.received += 1
            }
            Outcome::Overrun => {
                self.stats.received += 1;
                self.stats.overruns += 1;
            }
            Outcome::FifoOverflow => self.stats.fifo_overflows += 1,
            Outcome::Unmatched => self.stats.filtered += 1,
            Outcome::RateMismatch => self.stats.timing_errors += 1,
            Outcome::Sent | Outcome::Loopback => self.stats.transmitted += 1,
            Outcome::Inactive | Outcome::MissingAck | Outcome::BitError => {}
        }
    }
    fn finish(&mut self, r: &mut Registers, irq: &mut Interrupts, tx: Transmission) -> Outcome {
        self.last_match = None;
        self.last_rx_tick = tx.end;
        if !self.link.interrupted
            && let Sender::Controller(i) = tx.sender
            && matches!(tx.ack, Acknowledgement::ControlBitError { .. })
        {
            // The last failed attempt can already have disconnected
            // this controller. Keep its mailbox eligible after recovery.
            if (i >= 8 || r.word(self.base) & FIFO == 0)
                && matches!(r.word(self.slot(i.into())) >> 24 & 15, 12 | 14)
            {
                self.pending_tx |= 1u64 << i;
            }
            return Outcome::BitError;
        }
        if self.link.interrupted || !self.running(r) {
            // [ASSUMPTION MODE-03] A controller missing any part of a
            // frame cannot deliver it. An armed mailbox can contend at
            // the next opportunity when its clock resumes.
            if let Sender::Controller(i) = tx.sender
                && (i >= 8 || r.word(self.base) & FIFO == 0)
                && matches!(r.word(self.slot(i.into())) >> 24 & 15, 12 | 14)
            {
                self.pending_tx |= 1u64 << i;
            }
            return Outcome::Inactive;
        }
        let loopback = r.word(self.base + 4) & (1 << 12) != 0;
        match tx.sender {
            Sender::Controller(i) => {
                let p = self.slot(i.into());
                let cs = r.word(p);
                if i < 8 && r.word(self.base) & FIFO != 0 {
                    return Outcome::Inactive;
                }
                if tx.ack != Acknowledgement::Dominant {
                    // No completion code or interrupt for failed attempts.
                    if matches!(cs >> 24 & 15, 12 | 14) {
                        self.pending_tx |= 1u64 << i;
                    }
                    return if tx.rate != self.wire.rate() {
                        Outcome::RateMismatch
                    } else {
                        Outcome::MissingAck
                    };
                }
                // Table 18-6. Sending a remote request arms the same
                // mailbox for reception. Answers return to code 10.
                let next = match cs >> 24 & 15 {
                    12 if tx.frame.is_remote() => 4,
                    12 => 8,
                    14 => 10,
                    _ => return Outcome::Inactive,
                };
                r.put(p, (cs & 0xf0ff0000) | next << 24 | u32::from(self.stamp));
                self.flag(r, irq, i.into());
                if !loopback {
                    self.success(r, true)
                }
                if (loopback || r.word(self.base) & NO_SELF == 0)
                    && !(tx.frame.is_remote() && next == 10)
                {
                    self.accept(r, irq, tx.frame, self.stamp);
                }
                if loopback {
                    Outcome::Loopback
                } else {
                    Outcome::Sent
                }
            }
            _ if loopback => Outcome::Inactive,
            _ if tx.rate != self.timer.rate => Outcome::RateMismatch,
            _ => {
                self.success(r, false);
                self.accept(r, irq, tx.frame, self.stamp)
            }
        }
    }
    pub fn advance(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        now: u64,
        out: &mut Vec<Traffic>,
        sampler: &mut crate::can_sampler::Sampler,
        sample_gate: crate::gates::Line,
    ) {
        while self.deadline() <= now && self.deadline() != NEVER {
            let at = self.deadline();
            if at == self.receiver.deadline() {
                self.receiver.fire(r, irq);
                continue;
            }
            if at == self.link.error_tick {
                self.transmit_failure(r, irq, at);
                continue;
            }
            if self.recovery.as_ref().is_some_and(|state| state.due == at) {
                self.recovery_sample(r, irq, at);
                continue;
            }
            if let Some(tx) = self.wire.release(at) {
                self.start = NEVER;
                let outcome = self.finish(r, irq, tx);
                self.attempt_finished(r, irq, tx);
                self.record(outcome);
                out.push(Traffic {
                    channel: self.channel,
                    transfer: tx,
                    controller_hz: self.timer.rate,
                    mailbox: match tx.sender {
                        Sender::Controller(i) => Some(i),
                        _ => self.last_match,
                    },
                    outcome,
                });
                if self.pending_tx != 0 || self.wire.pending() != 0 {
                    self.request(at);
                }
            } else {
                self.start = NEVER;
                let candidate = if at < self.link.suspend_until {
                    if self.pending_tx != 0 {
                        self.start = self.link.suspend_until;
                    }
                    None
                } else {
                    self.candidate(r)
                };
                let ack = self.ack_for_local(r);
                if let Some(tx) = self
                    .wire
                    .start_with_ack(at, candidate, self.timer.rate, ack)
                {
                    self.attempt_started(r, irq, tx);
                    let internal = r.word(self.base + 4) & 0x1000 != 0
                        && matches!(tx.sender, Sender::Controller(_));
                    self.receiver.start(r, tx, internal);
                    sampler.advance(r, sample_gate.at(at));
                    if sample_gate.enabled && !internal {
                        sampler.start(r, self.channel, tx, sample_gate.at(at));
                    }
                    self.stamp = self
                        .timer
                        .at(at.saturating_add(REFERENCE_HZ.div_ceil(u64::from(tx.rate))));
                    if let Sender::Controller(i) = tx.sender {
                        self.pending_tx &= !(1u64 << i);
                    }
                }
            }
        }
    }
}
