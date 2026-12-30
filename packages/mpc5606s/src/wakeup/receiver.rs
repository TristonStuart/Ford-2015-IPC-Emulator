//! A physical RXD tap precedes FlexCAN bit timing, clock gates and
//! receive filtering. The board owns the wiring. PXD10RM Table 41-1.
use super::{BASE, Interrupts, PINS, Registers, WISR};
use crate::REFERENCE_HZ;
use can::{Channel, Transmission};

#[derive(Default, Clone)]
pub(crate) struct Receiver {
    source: Option<usize>,
    next: Option<(u64, bool)>,
    disconnected: bool,
}
impl Receiver {
    pub fn route(&mut self, bus: Channel, pad: Option<u8>) -> bool {
        self.source = match (bus, pad) {
            (_, None) => None,
            (Channel::Can0, Some(17 | 109)) | (Channel::Can1, Some(26 | 83 | 111)) => {
                PINS.iter().position(|&pin| Some(pin) == pad)
            }
            _ => return false,
        };
        self.next = None;
        true
    }
    pub fn start(&mut self, r: &Registers, tx: Transmission, loopback: bool) {
        self.disconnected = loopback;
        self.schedule(r, Some(tx), None);
    }
    pub fn deadline(&self) -> u64 {
        self.next.map_or(u64::MAX, |(tick, _)| tick)
    }
    /// [MODEL WK-03] WISR latches until explicitly cleared. Only the
    /// earliest edge that could set a fresh bit needs a scheduler entry.
    /// Re-evaluate the remaining bits after a mask change or W1C.
    pub fn schedule(&mut self, r: &Registers, tx: Option<Transmission>, after: Option<u64>) {
        self.next = None;
        let (Some(i), Some(tx)) = (self.source, tx) else {
            return;
        };
        let mask = 1 << i;
        if self.disconnected || r.word(WISR) & mask != 0 {
            return;
        }
        let falling = r.word(BASE + 0x2c) & mask != 0;
        let rising = r.word(BASE + 0x28) & mask != 0;
        if !falling && !rising {
            return;
        }
        // SOF is always dominant, including a contender that loses ACK.
        if falling && after.is_none_or(|tick| tick < tx.start) {
            self.next = Some((tx.start, false));
            return;
        }
        let mut previous = true;
        for (n, high) in tx.wire_levels().into_iter().enumerate() {
            if high == previous {
                continue;
            }
            previous = high;
            if if high { !rising } else { !falling } {
                continue;
            }
            let elapsed = (n as u64 * REFERENCE_HZ).div_ceil(u64::from(tx.rate));
            let at = tx.start.saturating_add(elapsed);
            if at < tx.end && after.is_none_or(|tick| at > tick) {
                self.next = Some((at, high));
                break;
            }
        }
    }
    pub fn fire(&mut self, r: &mut Registers, irq: &mut Interrupts) {
        if let (Some(i), Some((_, high))) = (self.source, self.next.take()) {
            super::edge(r, irq, PINS[i], high);
        }
    }
}
