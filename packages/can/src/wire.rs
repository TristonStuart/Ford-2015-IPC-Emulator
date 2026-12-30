//! Deterministic, independent classic CAN links. A host supplies time in
//! reference ticks. Nodes enqueue frames. The controller offers at most
//! one local candidate each arbitration round.
use crate::{Frame, Playback};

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
    Recorded,
    Vehicle,
    Adapter,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    Recorded,
    Vehicle,
    Adapter,
    Controller(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acknowledgement {
    Dominant,
    /// Recessive ACK slot followed by six dominant error bits.
    MissingActive,
    /// Recessive ACK slot followed by six recessive error bits.
    MissingPassive,
    /// No ACK slot. A simulated local transmit readback error ended
    /// the attempt during the control field, before data or CRC.
    ControlBitError {
        passive: bool,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transmission {
    pub ack: Acknowledgement,
    pub start: u64,
    pub end: u64,
    pub frame: Frame,
    pub sender: Sender,
    pub rate: u32,
}
impl Transmission {
    /// End of the first incorrect sample in the local controller's
    /// time domain. Gather the failure before any error delimiter.
    pub fn error_time(self, hz: u64) -> Option<u64> {
        let sample = match self.ack {
            Acknowledgement::Dominant => return None,
            Acknowledgement::MissingActive | Acknowledgement::MissingPassive => {
                self.frame.wire_bits() - 8
            }
            Acknowledgement::ControlBitError { .. } => self.frame.control_sample(),
        };
        Some(
            self.start
                .saturating_add((u64::from(sample) * hz).div_ceil(u64::from(self.rate))),
        )
    }
    /// Digital waveform observed on this virtual link. True is recessive.
    pub fn wire_levels(self) -> Vec<bool> {
        let mut levels = self.frame.wire_levels();
        let passive = match self.ack {
            Acknowledgement::Dominant => return levels,
            Acknowledgement::MissingActive | Acknowledgement::MissingPassive => {
                // Keep through the CRC delimiter. The ACK slot is recessive.
                levels.truncate(levels.len() - 9);
                levels.push(true);
                self.ack == Acknowledgement::MissingPassive
            }
            Acknowledgement::ControlBitError { passive } => {
                // [ASSUMPTION CAN-09] Local readback at the final reserved
                // control bit is recessive despite driving dominant. No
                // additional flags or retries come from ideal peers.
                levels.truncate(usize::from(self.frame.control_sample()) - 1);
                levels.push(true);
                passive
            }
        };
        levels.extend([passive; 6]);
        levels.extend([true; 8]);
        levels
    }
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
    MissingAck,
    BitError,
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
    playback: Playback,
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
            playback: Default::default(),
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
            Node::Recorded => Sender::Recorded,
            Node::Adapter => Sender::Adapter,
        };
        self.pending.push((sender, f));
    }
    /// Change the sequence of future releases. Already queued frames
    /// still take part in arbitration.
    pub fn set_playback(&mut self, playback: Playback) {
        self.playback = playback
    }
    pub fn playback(&self) -> &Playback {
        &self.playback
    }
    pub fn next_release(&self) -> u64 {
        self.playback.deadline().max(self.idle)
    }
    /// [ASSUMPTION CAN-05] The host vehicle and bus survive a board
    /// reset. Interrupt an outgoing local attempt and allow intermission.
    /// Keep queued peer traffic and any inbound frame on the wire.
    pub fn controller_reset(&mut self, now: u64) {
        if let Some(tx) = self.active
            && matches!(tx.sender, Sender::Controller(_))
        {
            self.active = None;
            self.idle = now.saturating_add((3 * self.hz).div_ceil(tx.rate.into()));
        }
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
        self.start_with_ack(at, local, self.rate, Acknowledgement::Dominant)
    }

    /// The ACK choice applies to the local candidate only. If an
    /// external node wins it retains its own nominal acknowledgement.
    pub fn start_with_ack(
        &mut self,
        at: u64,
        local: Option<(u8, Frame)>,
        local_rate: u32,
        ack: Acknowledgement,
    ) -> Option<Transmission> {
        if self.active.is_some() || at < self.idle || local.is_some() && local_rate == 0 {
            return None;
        }
        while let Some(sample) = self.playback.pop_due(at) {
            self.queue(sample.source, sample.frame);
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
        let actual = if matches!(sender, Sender::Controller(_)) {
            local_rate
        } else {
            self.rate
        };
        let duration = |bits: u16| (u64::from(bits) * self.hz).div_ceil(u64::from(actual));
        let ack = if matches!(sender, Sender::Controller(_)) {
            ack
        } else {
            Acknowledgement::Dominant
        };
        let bits = match ack {
            Acknowledgement::Dominant => frame.wire_bits(),
            Acknowledgement::MissingActive | Acknowledgement::MissingPassive => {
                frame.wire_bits() + 6
            }
            Acknowledgement::ControlBitError { .. } => frame.control_sample() + 14,
        };
        let transfer = Transmission {
            ack,
            start: at,
            end: at.saturating_add(duration(bits)),
            frame,
            sender,
            rate: actual,
        };
        self.idle = at.saturating_add(duration(bits + 3));
        self.active = Some(transfer);
        self.active
    }
}
