//! ISO-TP normal-addressing framing for the virtual adapter. Times are
//! measured in emulated milliseconds and progress only when the bench runs.
use super::{Adapter, Address};
use can::Frame;

#[derive(Clone)]
pub(super) struct Receive {
    first: Frame,
    flow: Option<Address>,
    block_left: u8,
    total: usize,
    data: Vec<u8>,
    next: u8,
    until: u64,
}
#[derive(Clone)]
pub(super) struct Transmit {
    address: Address,
    data: Vec<u8>,
    offset: usize,
    seq: u8,
    window: Option<u8>,
    spacing: u64,
    next: u64,
    timeout: u64,
}
impl Adapter {
    fn pad(&self, addr: Address, payload: &[u8]) -> Option<Frame> {
        if payload.len() > 8 {
            return None;
        }
        let pad = self.binary && self.dvi.options[14] != 0 || !self.binary && self.elm.auto;
        if pad {
            let mut data = [if self.binary { self.dvi.options[13] } else { 0 }; 8];
            data[..payload.len()].copy_from_slice(payload);
            addr.frame(&data)
        } else {
            addr.frame(payload)
        }
    }
    pub(super) fn transmit(&mut self, address: Address, data: &[u8], format: bool) -> bool {
        if !format {
            if let Some(frame) = self.pad(address, data) {
                self.queue(frame);
                return true;
            }
            return false;
        }
        // [MODEL FT-01] Classic normal-addressing ISO-TP, 12-bit lengths.
        // One ongoing transmit chain. The raw mode carries arbitrary frames.
        if data.is_empty() || data.len() > 4095 || self.tx.is_some() {
            return false;
        }
        let mut first = Vec::with_capacity(8);
        if data.len() <= 7 {
            first.push(data.len() as u8);
            first.extend_from_slice(data);
        } else {
            first.extend_from_slice(&(0x1000 | data.len() as u16).to_be_bytes());
            first.extend_from_slice(&data[..6]);
            self.tx = Some(Transmit {
                address,
                data: data.to_vec(),
                offset: 6,
                seq: 1,
                window: Some(0),
                spacing: 0,
                next: self.now,
                timeout: self.now + 1000,
            });
        }
        self.queue(self.pad(address, &first).unwrap());
        true
    }
    // [MODEL FT-04] An open message belongs to its admitted CAN ID and
    // flow route. Editing an unrelated filter should not disrupt it.
    pub(super) fn recheck_receivers(&mut self) {
        self.rx.retain(|_, r| {
            self.dvi.accepts(r.first, self.dvi.rate()) && self.dvi.flow_id(r.first) == r.flow
        });
    }

    // Return the number of consecutive frames before another CTS is due.
    // Zero means no further grants, including passive reception.
    fn send_flow_control(&mut self, flow: Option<Address>) -> u8 {
        let Some(address) = flow else { return 0 };
        let bytes = if self.binary {
            &self.dvi.flow
        } else {
            &self.elm.flow
        };
        let Some(frame) = self.pad(address, bytes) else {
            return 0;
        };
        self.queue(frame);
        match frame.data() {
            [0x30, block, _, ..] => *block,
            _ => 0,
        }
    }

    pub(super) fn receive_segment(&mut self, f: Frame) {
        let bytes = f.data();
        let Some(&pci) = bytes.first() else {
            return;
        };
        let key = (f.is_extended(), f.id());
        let low = pci & 15;
        match pci >> 4 {
            0 => {
                self.rx.remove(&key);
                if low == 0 || usize::from(low) >= bytes.len() {
                    return;
                }
                if self.binary {
                    self.dvi_receive(f, None);
                } else {
                    self.elm_receive(f, &bytes[1..=usize::from(low)]);
                }
            }
            1 => {
                self.rx.remove(&key);
                if bytes.len() != 8 {
                    return;
                }
                let total = usize::from(low) * 256 + usize::from(bytes[1]);
                if total < 8 {
                    return;
                }
                let flow = if self.binary {
                    self.dvi.flow_id(f)
                } else {
                    self.elm.flow_id(f)
                };
                let block_left = self.send_flow_control(flow);
                if let Some(q) = &mut self.pending {
                    q.until = self.now + 1000;
                }
                self.rx.insert(
                    key,
                    Receive {
                        first: f,
                        flow,
                        block_left,
                        total,
                        data: bytes[2..].to_vec(),
                        next: 1,
                        until: self.now + 1000,
                    },
                );
            }
            2 => {
                let Some(mut state) = self.rx.remove(&key) else {
                    return;
                };
                // [MODEL FT-01] Only the final CF can be shorter than the
                // first frame. Never splice later bytes over a missing tail.
                let n = (state.total - state.data.len()).min(7);
                if low != state.next || bytes.len() <= n {
                    return;
                }
                state.data.extend_from_slice(&bytes[1..=n]);
                if state.data.len() == state.total {
                    if self.binary {
                        self.dvi_receive(state.first, Some(&state.data));
                    } else {
                        self.elm_receive(state.first, &state.data);
                    }
                } else {
                    if state.block_left > 0 {
                        state.block_left -= 1;
                        if state.block_left == 0 {
                            state.block_left = self.send_flow_control(state.flow);
                        }
                    }
                    state.next = (state.next + 1) & 15;
                    state.until = self.now + 1000;
                    if let Some(q) = &mut self.pending {
                        q.until = state.until;
                    }
                    self.rx.insert(key, state);
                }
            }
            3 => self.receive_flow_control(f),
            _ => {}
        }
    }

    pub(super) fn receive_flow_control(&mut self, f: Frame) {
        let [pci @ 0x30..=0x3f, block, separation, ..] = f.data() else {
            return;
        };
        let Some(tx) = &mut self.tx else { return };
        // The caller already checked ELM's query address or DVI filters.
        // Only a waiting transmitter can consume a new grant.
        if tx.window != Some(0) || self.binary && !self.dvi.controls(f, tx.address) {
            return;
        }
        match pci {
            0x30 => {
                tx.window = (*block != 0).then_some(*block);
                tx.spacing = match separation {
                    0..=127 => u64::from(*separation),
                    0xf1..=0xf9 => 1,
                    _ => 127,
                };
                // A fast grant cannot erase the previous CF's separation time.
                tx.next = tx.next.max(self.now);
                tx.timeout = self.now + 1000;
                self.update_transport();
            }
            0x31 => {
                tx.timeout = self.now + 1000;
                if let Some(q) = &mut self.pending {
                    q.until = tx.timeout;
                }
            }
            _ => self.tx = None,
        }
    }

    pub(super) fn update_transport(&mut self) {
        self.rx.retain(|_, r| r.until > self.now);
        let Some(mut tx) = self.tx.take() else {
            return;
        };
        if self.now >= tx.timeout {
            return;
        }
        if tx.window != Some(0) && tx.next <= self.now {
            let end = (tx.offset + 7).min(tx.data.len());
            let mut cf = vec![0x20 | tx.seq];
            cf.extend_from_slice(&tx.data[tx.offset..end]);
            self.queue(self.pad(tx.address, &cf).unwrap());
            tx.offset = end;
            tx.seq = (tx.seq + 1) & 15;
            if let Some(block) = &mut tx.window {
                *block -= 1;
            }
            tx.next = self.now + tx.spacing.max(1);
            tx.timeout = self.now + 1000;
            if let Some(q) = &mut self.pending {
                q.until = tx.timeout;
            }
        }
        if tx.offset < tx.data.len() {
            self.tx = Some(tx);
        }
    }
}
