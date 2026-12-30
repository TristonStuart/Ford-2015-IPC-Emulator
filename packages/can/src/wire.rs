//! Deterministic, independent classic CAN links. A host supplies time in
//! reference ticks. Nodes enqueue frames. The controller offers at most
//! one local candidate each arbitration round.
use crate::Frame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Channel {
    Can0,
    Can1,
}
impl Channel {
    pub const ALL: [Self; 2] = [Self::Can0, Self::Can1];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Vehicle,
    Adapter,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    Vehicle,
    Adapter,
    Controller(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transmission {
    pub start: u64,
    pub end: u64,
    pub frame: Frame,
    pub sender: Sender,
    pub rate: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Received,
    Unmatched,
    Overrun,
    /// Lost frame. FIFO was full and no regular mailbox matched.
    FifoOverflow,
    /// Exact remote match. Transmission still competes in arbitration.
    ResponseQueued,
    Deferred,
    Inactive,
    RateMismatch,
    Sent,
    Loopback,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Traffic {
    pub channel: Channel,
    pub transfer: Transmission,
    pub outcome: Outcome,
    pub mailbox: Option<u8>,
    pub controller_hz: u32,
}

#[derive(Clone)]
pub struct Wire {
    hz: u64,
    rate: u32,
    idle: u64,
    active: Option<Transmission>,
    pending: Vec<(Sender, Frame)>,
}
impl Wire {
    pub fn new(ticks_per_second: u64, rate: u32) -> Self {
        assert!(rate > 0 && ticks_per_second >= u64::from(rate));
        Self {
            hz: ticks_per_second,
            rate,
            idle: 0,
            active: None,
            pending: Vec::new(),
        }
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn set_rate(&mut self, rate: u32) -> bool {
        if rate == 0 || u64::from(rate) > self.hz || self.active.is_some() {
            return false;
        }
        self.rate = rate;
        true
    }
    pub fn queue(&mut self, node: Node, f: Frame) {
        let sender = match node {
            Node::Vehicle => Sender::Vehicle,
            Node::Adapter => Sender::Adapter,
        };
        self.pending.push((sender, f));
    }
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
    pub fn active(&self) -> Option<Transmission> {
        self.active
    }
    pub fn next_idle(&self) -> u64 {
        self.idle
    }
    pub fn release(&mut self, now: u64) -> Option<Transmission> {
        if self.active.is_some_and(|tx| tx.end <= now) {
            self.active.take()
        } else {
            None
        }
    }
    /// [MODEL CAN-04] Lossless contenders wait through intermission.
    /// Equal arbitration fields use enqueue order, without collision errors.
    pub fn start(&mut self, at: u64, local: Option<(u8, Frame)>) -> Option<Transmission> {
        if self.active.is_some() || at < self.idle {
            return None;
        }
        let winner = self
            .pending
            .iter()
            .enumerate()
            .min_by_key(|(_, (_, f))| f.arbitration_key());
        let (sender, frame) = match (winner, local) {
            (Some((i, (_, f))), l)
                if l.is_none_or(|(_, g)| f.arbitration_key() <= g.arbitration_key()) =>
            {
                self.pending.remove(i)
            }
            (_, Some((mb, f))) => (Sender::Controller(mb), f),
            _ => return None,
        };
        let duration = |bits: u16| (u64::from(bits) * self.hz).div_ceil(u64::from(self.rate));
        let bits = frame.wire_bits();
        let transfer = Transmission {
            start: at,
            end: at.saturating_add(duration(bits)),
            frame,
            sender,
            rate: self.rate,
        };
        self.idle = at.saturating_add(duration(bits + 3));
        self.active = Some(transfer);
        self.active
    }
}
