//! FlexCAN receive FIFO. PXD10RM §§18.3.3, 18.4.5 and 18.4.7.
//! FEN assigns MB0..7 to the FIFO. Its filter table lives at 0xe0.
//! These are the guest's hardware ID filters. There are no service or
//! application-dependent rules on the virtual wire.
use super::*;
use std::collections::VecDeque;

const CAPACITY: usize = 6;
pub(super) const AVAILABLE: u32 = 1 << 5;
#[derive(Clone, Default)]
pub(super) struct ReceiveQueue(VecDeque<(Frame, u16)>);

fn matches(frame: Frame, format: u32, table: u32, mask: u32) -> bool {
    let extended = frame.is_extended();
    let id = frame.id();
    let flags = u32::from(frame.is_remote()) << 31 | u32::from(extended) << 30;
    match format {
        0 => {
            let key = flags | if extended { id << 1 } else { id << 19 };
            let valid = if extended { 0xffff_fffe } else { 0xfff8_0000 };
            (table ^ key) & mask & valid == 0
        }
        1 => {
            let key = (flags >> 16) | if extended { id >> 15 } else { id << 3 };
            let valid = if extended { 0xffff } else { 0xfff8 };
            [0, 16]
                .into_iter()
                .any(|shift| ((table >> shift) ^ key) & (mask >> shift) & valid == 0)
        }
        2 => {
            let key = if extended { id >> 21 } else { id >> 3 };
            [0, 8, 16, 24]
                .into_iter()
                .any(|shift| ((table >> shift) ^ key) & (mask >> shift) & 255 == 0)
        }
        _ => false,
    }
}
impl Port {
    pub(super) fn fifo_matches(&self, r: &Registers, frame: Frame) -> bool {
        let mode = r.word(self.base);
        let format = (mode >> 8) & 3;
        (0..8).any(|i| {
            let mask = if mode & BCC != 0 {
                0x880 + 4 * i
            } else {
                match i {
                    6 => 20,
                    7 => 24,
                    _ => 16,
                }
            };
            matches(
                frame,
                format,
                r.word(self.base + 0xe0 + 4 * i),
                r.word(self.base + mask),
            )
        })
    }
    pub(super) fn fifo_full(&self) -> bool {
        self.fifo.0.len() == CAPACITY
    }
    pub(super) fn push_fifo(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        f: Frame,
        stamp: u16,
    ) {
        self.fifo.0.push_back((f, stamp));
        self.last_match = Some(0);
        if self.fifo.0.len() == 1 {
            self.expose_head(r, irq)
        }
        if self.fifo.0.len() == 4 {
            self.flag(r, irq, 6)
        }
    }
    pub(super) fn pop_fifo(&mut self, r: &mut Registers, irq: &mut Interrupts) {
        self.fifo.0.pop_front();
        self.expose_head(r, irq);
    }
    fn expose_head(&self, r: &mut Registers, irq: &mut Interrupts) {
        // [MODEL CAN-06] Move-in and exposure of the next head happen
        // at the triggering event. With no entry, leave old data visible
        // but keep AVAILABLE clear. FIFO CS has no mailbox CODE field.
        if let Some(&(f, stamp)) = self.fifo.0.front() {
            mailbox::store_frame(r, self.slot(0), f, stamp, 0);
            self.flag(r, irq, 5)
        }
    }
    pub(super) fn reassign_fifo(&mut self, r: &mut Registers, irq: &mut Interrupts) {
        self.fifo.0.clear();
        self.pending_tx &= !0xff;
        self.serviced &= !0xff;
        if self.locked.is_some_and(|n| n < 8) {
            self.locked = None;
            self.waiting = None;
        }
        let flags = self.base + 48;
        r.put(flags, r.word(flags) & !0xff);
        self.sync_irq(r, irq);
    }
}
