//! Message buffer matching and locking. PXD10RM §§18.4.3–18.4.6.
use super::*;
const IDE: u32 = 1 << 21;
const RTR: u32 = 1 << 20;
const SRR: u32 = 1 << 22;
const EMPTY: u32 = 4;
const FULL: u32 = 2;
const OVERRUN: u32 = 6;

#[derive(Clone, Copy)]
pub(super) struct Waiting {
    index: u32,
    frame: Frame,
    stamp: u16,
}
fn identifier(f: Frame) -> u32 {
    if f.is_extended() {
        f.id()
    } else {
        f.id() << 18
    }
}
pub(super) fn store_frame(r: &mut Registers, p: u32, frame: Frame, stamp: u16, code: u32) {
    let flags =
        if frame.is_extended() { IDE | SRR } else { 0 } | if frame.is_remote() { RTR } else { 0 };
    r.put(
        p,
        (code << 24) | flags | u32::from(frame.dlc()) << 16 | u32::from(stamp),
    );
    r.put(p + 4, identifier(frame));
    if !frame.is_remote() {
        for (j, &byte) in frame.data().iter().enumerate() {
            r.set(p + 8 + j as u32, Width::Byte, u32::from(byte));
        }
    }
}
impl Port {
    pub(super) fn slot(&self, i: u32) -> u32 {
        self.base + 128 + i * 16
    }
    fn mask(&self, r: &Registers, i: u32) -> u32 {
        if r.word(self.base) & BCC != 0 {
            r.word(self.base + 0x880 + 4 * i)
        } else {
            r.word(
                self.base
                    + match i {
                        14 => 20,
                        15 => 24,
                        _ => 16,
                    },
            )
        }
    }
    fn publish(&mut self, r: &mut Registers, irq: &mut Interrupts, w: Waiting, overrun: bool) {
        let Waiting {
            index,
            frame,
            stamp,
        } = w;
        let p = self.slot(index);
        store_frame(r, p, frame, stamp, if overrun { OVERRUN } else { FULL });
        self.serviced &= !(1u64 << index);
        self.flag(r, irq, index);
    }
    pub(super) fn accept(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        frame: Frame,
        stamp: u16,
    ) -> Outcome {
        if !self.running(r) {
            return Outcome::Inactive;
        }
        let mcr = r.word(self.base);
        let first = if mcr & FIFO != 0 { 8 } else { 0 };
        let hit = first == 8 && self.fifo_matches(r, frame);
        if hit && !self.fifo_full() {
            self.push_fifo(r, irq, frame, stamp);
            return Outcome::Received;
        }
        // §18.4.8.1. Remote requests compare the complete identifier
        // against a remote-answer mailbox, independent of RX masks.
        // A FIFO match (even if lost) never requests an automatic reply.
        if frame.is_remote() {
            if hit {
                self.flag(r, irq, 7);
                return Outcome::FifoOverflow;
            }
            for i in first..=(mcr & 63) {
                let p = self.slot(i);
                let cs = r.word(p);
                if cs >> 24 & 15 == 10
                    && (cs & IDE != 0) == frame.is_extended()
                    && self.frame(r, i).id() == frame.id()
                {
                    r.put(p, cs | 4 << 24);
                    self.pending_tx |= 1u64 << i;
                    self.last_match = Some(i as u8);
                    self.request(self.last_rx_tick);
                    return Outcome::ResponseQueued;
                }
            }
            return Outcome::Unmatched;
        }
        // A full FIFO allows the remaining regular mailboxes to match.
        let mut candidate = None;
        for i in first..=(mcr & 63) {
            let p = self.slot(i);
            let cs = r.word(p);
            let code = cs >> 24 & 15;
            if !matches!(code, EMPTY | FULL | OVERRUN) || (cs & IDE != 0) != frame.is_extended() {
                continue;
            }
            let mask = self.mask(r, i)
                & if frame.is_extended() {
                    0x1fff_ffff
                } else {
                    0x1ffc_0000
                };
            if (r.word(p + 4) ^ identifier(frame)) & mask != 0 {
                continue;
            }
            let free =
                self.locked != Some(i) && (code == EMPTY || self.serviced & (1u64 << i) != 0);
            candidate = Some((i, free));
            if free || mcr & BCC == 0 {
                break;
            }
        }
        let Some((index, free)) = candidate else {
            if hit {
                self.flag(r, irq, 7);
                return Outcome::FifoOverflow;
            }
            return Outcome::Unmatched;
        };
        self.last_match = Some(index as u8);
        if index == first && r.word(self.base + 4) & 0x20 != 0 {
            self.timer.set(0, self.last_rx_tick);
        }
        let arrival = Waiting {
            index,
            frame,
            stamp,
        };
        if self.locked == Some(index) {
            // One serial message buffer while a CPU reader holds this slot.
            self.waiting = Some(arrival);
            return Outcome::Deferred;
        }
        self.publish(r, irq, arrival, !free);
        if free {
            Outcome::Received
        } else {
            Outcome::Overrun
        }
    }
    pub(super) fn unlock(&mut self, r: &mut Registers, irq: &mut Interrupts) {
        if let Some(i) = self.locked.take() {
            self.serviced |= 1u64 << i;
            if let Some(w) = self.waiting.take() {
                self.publish(r, irq, w, false);
            }
        }
    }
    pub(super) fn lock(&mut self, r: &mut Registers, irq: &mut Interrupts, i: u32) {
        if self.locked == Some(i) {
            return;
        }
        self.unlock(r, irq);
        let code = r.word(self.slot(i)) >> 24 & 15;
        if matches!(code, FULL | OVERRUN) || (code == EMPTY && r.word(self.base) & BCC == 0) {
            self.locked = Some(i);
        }
    }
    pub(super) fn control_written(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        i: u32,
        now: u64,
    ) {
        let bit = 1u64 << i;
        let p = self.slot(i);
        let cs = r.word(p);
        self.serviced &= !bit;
        if self.locked == Some(i) {
            self.locked = None;
            self.waiting = None;
        }
        self.pending_tx &= !bit;
        match cs >> 24 & 15 {
            12 | 14 => {
                self.pending_tx |= bit;
                self.request(now);
            }
            9 if r.word(self.base) & (1 << 12) != 0 => self.flag(r, irq, i),
            _ => {}
        }
    }
    fn frame(&self, r: &Registers, i: u32) -> Frame {
        let p = self.slot(i);
        let cs = r.word(p);
        let raw = r.word(p + 4);
        let extended = cs & IDE != 0;
        let id = if extended {
            raw & 0x1fff_ffff
        } else {
            (raw >> 18) & 0x7ff
        };
        let len = ((cs >> 16) & 15).min(8) as usize;
        if cs & RTR != 0 {
            return Frame::remote(id, extended, len as u8).unwrap();
        }
        let data = (u64::from(r.word(p + 8)) << 32 | u64::from(r.word(p + 12))).to_be_bytes();
        if extended {
            Frame::extended(id, &data[..len]).unwrap()
        } else {
            Frame::new(id as u16, &data[..len]).unwrap()
        }
    }
    pub(super) fn candidate(&self, r: &Registers) -> Option<(u8, Frame)> {
        if self.pending_tx == 0 || !self.running(r) || r.word(self.base + 4) & 8 != 0 {
            return None;
        }
        let mcr = r.word(self.base);
        let mut bits = self.pending_tx & (u64::MAX >> (63 - (mcr & 63)));
        let mut best = None;
        while bits != 0 {
            let i = bits.trailing_zeros();
            bits &= bits - 1;
            let f = self.frame(r, i);
            let priority = if mcr & (1 << 13) != 0 {
                r.word(self.slot(i) + 4) >> 29
            } else {
                0
            };
            let key = (priority, f.arbitration_key(), i);
            if best.is_none_or(|(old, _)| key < old) {
                best = Some((key, (i as u8, f)));
            }
            if r.word(self.base + 4) & 16 != 0 {
                break;
            }
        }
        best.map(|(_, v)| v)
    }
}
