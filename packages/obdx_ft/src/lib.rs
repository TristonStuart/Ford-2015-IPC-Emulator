//! Virtual FT serial adapter. Owns adapter framing and link state only.
//! It never consults program images, CPU registers, diagnostic service IDs
//! or vehicle signals. Network replies must arrive through observe().
mod dvi;
mod elm;
mod transport;
use can::{Channel, Frame, Outcome, Sender, Traffic};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Address {
    id: u32,
    extended: bool,
}
impl Address {
    fn new(id: u32, extended: bool) -> Option<Self> {
        (id <= if extended { 0x1fff_ffff } else { 0x7ff }).then_some(Self { id, extended })
    }
    fn from_frame(f: Frame) -> Self {
        Self {
            id: f.id(),
            extended: f.is_extended(),
        }
    }
    fn frame(self, data: &[u8]) -> Option<Frame> {
        if self.extended {
            Frame::extended(self.id, data).ok()
        } else {
            Frame::new(self.id as u16, data).ok()
        }
    }
    fn matches(self, f: Frame) -> bool {
        self == Self::from_frame(f)
    }
}

#[derive(Clone, Default)]
pub struct Adapter {
    binary: bool,
    line: Vec<u8>,
    bad_line: bool,
    output: Vec<u8>,
    frames: Vec<(Channel, u32, Frame)>,
    elm: elm::Settings,
    dvi: dvi::Settings,
    tx: Option<transport::Transmit>,
    rx: BTreeMap<(bool, u32), transport::Receive>,
    pending: Option<elm::Query>,
    now: u64,
}
impl Adapter {
    pub fn rate(&self) -> u32 {
        if self.binary {
            self.dvi.rate()
        } else {
            self.elm.rate()
        }
    }
    pub fn is_binary(&self) -> bool {
        self.binary
    }
    pub fn channel(&self) -> Channel {
        if self.binary && self.dvi.network == 4 {
            Channel::Can0
        } else {
            Channel::Can1
        }
    }
    pub fn drain_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.output)
    }
    pub fn drain_frames(&mut self) -> Vec<(Channel, u32, Frame)> {
        std::mem::take(&mut self.frames)
    }
    fn queue(&mut self, f: Frame) {
        self.frames.push((self.channel(), self.rate(), f));
    }
    fn reset(&mut self) {
        self.binary = false;
        self.line.clear();
        self.bad_line = false;
        self.elm = Default::default();
        self.dvi = Default::default();
        self.cancel_transport();
    }
    fn cancel_transport(&mut self) {
        self.pending = None;
        self.tx = None;
        self.rx.clear();
    }
    /// Accept arbitrary fragmented serial chunks. Timing is on the same
    /// virtual clock as the bench. There is no physical port dependency.
    pub fn feed(&mut self, bytes: &[u8], ms: u64) {
        self.advance(ms);
        for &b in bytes {
            if self.binary {
                self.dvi_byte(b);
            } else {
                self.elm_byte(b);
            }
        }
    }
    pub fn advance(&mut self, ms: u64) {
        self.now = ms;
        if self.pending.as_ref().is_some_and(|q| ms >= q.until) {
            self.answer_elm("NO DATA");
            self.cancel_transport();
        }
        self.update_transport();
    }
    /// Observe completed traffic in order. Acknowledging a DVI write says
    /// nothing about whether the guest has received or answered the frame.
    pub fn observe(&mut self, event: Traffic, ms: u64) {
        if event.channel != self.channel()
            || matches!(event.transfer.sender, Sender::Adapter)
            || event.outcome == Outcome::Loopback
        {
            return;
        }
        if matches!(event.transfer.sender, Sender::Controller(_)) && event.outcome != Outcome::Sent
        {
            return;
        }
        self.advance(ms);
        let f = event.transfer.frame;
        if self.binary {
            if !self.dvi.accepts(f, event.transfer.rate) {
                return;
            }
            if self.dvi.options[11] == 0 {
                self.dvi_receive(f, f.data());
                return;
            }
        } else {
            if !self
                .elm
                .accepts(f, event.transfer.rate, self.pending.as_ref())
            {
                return;
            }
            if !self.elm.auto {
                self.elm_receive(f, f.data());
                return;
            }
        }
        if !f.is_remote() {
            self.receive_segment(f);
        }
    }
}
