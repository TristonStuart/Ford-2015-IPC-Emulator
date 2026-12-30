//! ISO-TP normal-addressing framing for the virtual adapter. Times are
//! measured in emulated milliseconds and progress only when the bench runs.
use super::{Adapter, Address};
use can::Frame;

#[derive(Clone)]
pub(super) struct Receive {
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
    pub(super) fn receive_segment(&mut self, f: Frame) {
        let bytes = f.data();
        let Some(&pci) = bytes.first() else {
            return;
        };
        let key = (f.is_extended(), f.id());
        let low = pci & 15;
        match pci >> 4 {
            0 if low > 0 && usize::from(low) < bytes.len() => {
                self.rx.remove(&key);
                self.deliver(f, &bytes[1..=usize::from(low)]);
            }
            1 if bytes.len() == 8 => {
                let total = usize::from(low) * 256 + usize::from(bytes[1]);
                if total < 8 {
                    return;
                }
                let flow = if self.binary {
                    self.dvi.flow_id(f)
                } else {
                    self.elm.flow_id(f)
                };
                if let Some(addr) = flow {
                    let data = if self.binary {
                        &self.dvi.flow[..]
                    } else {
                        &self.elm.flow[..]
                    };
                    if let Some(frame) = self.pad(addr, data) {
                        self.queue(frame);
                    }
                }
                if let Some(q) = &mut self.pending {
                    q.until = self.now + 1000;
                }
                self.rx.insert(
                    key,
                    Receive {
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
                if low != state.next || bytes.len() < 2 {
                    return;
                }
                let n = (state.total - state.data.len()).min(bytes.len() - 1);
                state.data.extend_from_slice(&bytes[1..=n]);
                if state.data.len() == state.total {
                    self.deliver(f, &state.data);
                } else {
                    state.next = (state.next + 1) & 15;
                    state.until = self.now + 1000;
                    if let Some(q) = &mut self.pending {
                        q.until = state.until;
                    }
                    self.rx.insert(key, state);
                }
            }
            3 if bytes.len() >= 3 => {
                let Some(tx) = &mut self.tx else {
                    return;
                };
                // Flow control must be associated with the active request.
                if self.binary
                    && self.dvi.flow_id(f) != Some(tx.address)
                    && !(tx.address.id.checked_add(8) == Some(f.id())
                        && f.is_extended() == tx.address.extended)
                {
                    return;
                }
                match low {
                    0 => {
                        tx.window = (bytes[1] != 0).then_some(bytes[1]);
                        tx.spacing = match bytes[2] {
                            0..=127 => u64::from(bytes[2]),
                            0xf1..=0xf9 => 1,
                            _ => 127,
                        };
                        tx.next = self.now;
                        tx.timeout = self.now + 1000;
                        self.update_transport();
                    }
                    1 => tx.timeout = self.now + 1000,
                    _ => self.tx = None,
                }
            }
            _ => {}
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
    fn deliver(&mut self, f: Frame, data: &[u8]) {
        if self.binary {
            self.dvi_receive(f, data)
        } else {
            self.elm_receive(f, data)
        }
    }
}
