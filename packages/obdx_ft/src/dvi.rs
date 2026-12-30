//! Binary framing and adapter settings. See the OBDX Pro DVI protocol
//! reference, sections 1.2, 1.3 and 4. The FT identity below is synthetic.
use super::{Adapter, Address};
use can::Frame;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Settings {
    pub network: u8,
    enabled: u8,
    pub options: [u8; 32],
    filters: BTreeMap<(u8, u8), [u8; 17]>,
    pub flow: Vec<u8>,
}
impl Default for Settings {
    fn default() -> Self {
        let mut options = [0; 32];
        for i in [11, 14, 15] {
            options[i] = 1;
        }
        Self {
            network: 2,
            enabled: 0,
            options,
            filters: BTreeMap::new(),
            flow: vec![0x30, 0, 0],
        }
    }
}
fn id(data: &[u8]) -> u32 {
    u32::from_be_bytes(data[..4].try_into().unwrap())
}
fn hit(row: &[u8; 17], f: Frame) -> bool {
    row[4] != 0
        && row[2] == u8::from(f.is_extended())
        && (f.id() ^ id(&row[5..])) & id(&row[9..]) == 0
}
impl Settings {
    pub fn rate(&self) -> u32 {
        match self.options[21] {
            0 if self.network == 4 => 125_000,
            0 | 6 => 500_000,
            _ => 0,
        }
    }
    pub fn accepts(&self, f: Frame, rate: u32) -> bool {
        if self.enabled == 0 || self.rate() != rate {
            return false;
        }
        // [MODEL FT-04] Filters are programmed by the virtual client.
        // BLOCK wins. With no enabled PASS/FLOW filters, hear all other IDs.
        let mut any = false;
        let mut allowed = false;
        for row in self.filters.values().filter(|r| r[4] != 0) {
            if row[3] == 2 {
                if hit(row, f) {
                    return false;
                }
            } else {
                any = true;
                allowed |= hit(row, f);
            }
        }
        !any || allowed
    }
    pub fn flow_id(&self, f: Frame) -> Option<Address> {
        if self.enabled != 1 {
            return None;
        }
        let row = self.filters.values().find(|r| r[3] == 1 && hit(r, f))?;
        Address::new(id(&row[13..]), row[2] == 1)
    }

    /// [MODEL FT-04] Prefer the client's FLOW mapping in both directions.
    /// Guess a reply at request + 8 only when neither end has a mapping.
    pub fn controls(&self, f: Frame, request: Address) -> bool {
        if let Some(mapped) = self.flow_id(f) {
            return mapped == request;
        }
        f.is_extended() == request.extended
            && f.id() == request.id + 8
            && !self.filters.values().any(|row| {
                row[4] != 0
                    && row[3] == 1
                    && row[2] == u8::from(request.extended)
                    && id(&row[13..]) == request.id
            })
    }
}
fn long(code: u8) -> bool {
    matches!(code, 9 | 0x11 | 0x27 | 0x37)
}
fn checksum(bytes: &[u8]) -> u8 {
    !bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

impl Adapter {
    pub(super) fn dvi_byte(&mut self, b: u8) {
        self.line.push(b);
        let header = if long(self.line[0]) { 3 } else { 2 };
        if self.line.len() < header {
            return;
        }
        let n = if header == 2 {
            self.line[1] as usize
        } else {
            u16::from_be_bytes([self.line[1], self.line[2]]) as usize
        };
        if self.line.len() == header + n + 1 {
            let line = std::mem::take(&mut self.line);
            let command = line[0];
            if checksum(&line) != 0 {
                self.nak(command, 4);
                return;
            }
            self.handle_dvi(command, &line[header..header + n])
        }
    }
    fn emit(&mut self, command: u8, data: &[u8]) {
        let i = self.output.len();
        self.output.push(command);
        if long(command) {
            self.output.push((data.len() >> 8) as u8);
        }
        self.output.push(data.len() as u8);
        self.output.extend_from_slice(data);
        self.output.push(checksum(&self.output[i..]));
    }
    fn nak(&mut self, command: u8, error: u8) {
        self.emit(0x7f, &[command, error]);
    }
    /// [MODEL FT-08] DVI reference 1.0.1, reset sequence. The binary
    /// reboot acknowledgement precedes the host's separate ATZ probe.
    pub(super) fn dvi_reboot(&mut self) {
        self.reset();
        self.emit(0x35, &[]);
    }
    fn handle_dvi(&mut self, cmd: u8, d: &[u8]) {
        match (cmd, d) {
            (0x25, []) => self.dvi_reboot(),
            (0x27, [1, ..]) => self.emit(0x37, d),
            (0x22, [i]) => {
                let value: &[u8] = match i {
                    0 => &[1, 0, 0, 0],
                    1 => &[0, 9, 0, 0],
                    2 => b"FT",
                    3 => b"OBDX Pro FT",
                    4 => b"FR33VIRTUAL1",
                    5 => &[20, 0],
                    6 => &[1],
                    _ => {
                        self.nak(cmd, 6);
                        return;
                    }
                };
                let mut payload = vec![*i];
                payload.extend_from_slice(value);
                self.emit(0x32, &payload);
            }
            (0x31, [1]) => self.emit(0x41, &[1, self.dvi.network]),
            (0x31, [1, network @ (2 | 4)]) => {
                self.cancel_transport();
                self.dvi = Settings {
                    network: *network,
                    ..Settings::default()
                };
                self.emit(0x41, d);
            }
            (0x31, [2]) => self.emit(0x41, &[2, self.dvi.enabled]),
            (0x31, [2, n @ 0..=2]) => {
                self.dvi.enabled = *n;
                if *n != 1 {
                    self.cancel_transport();
                }
                self.emit(0x41, d);
            }
            (0x31, [6, n @ 0..=1]) => {
                self.emit(0x41, d);
                if *n == 0 {
                    self.reset();
                }
            }
            (0x31, [1 | 2 | 6, ..]) => self.nak(cmd, 7),
            (0x34, [0, i, format, kind, on, ..]) if d.len() == 17 => {
                if *format > 1 || *kind > 2 || *on > 1 {
                    self.nak(cmd, 7);
                    return;
                }
                self.dvi
                    .filters
                    .insert((*i, *format), d.try_into().unwrap());
                self.recheck_receivers();
                self.emit(0x44, d);
            }
            (0x34, [0, i, format]) => {
                if let Some(filter) = self.dvi.filters.get(&(*i, *format)).copied() {
                    self.emit(0x44, &filter)
                } else {
                    self.nak(cmd, 7)
                }
            }
            (0x34, [0x24]) => {
                self.dvi.filters.clear();
                self.recheck_receivers();
                self.emit(0x44, d);
            }
            (0x34, [9, bytes @ ..]) if (1..=8).contains(&bytes.len()) => {
                self.dvi.flow = bytes.to_vec();
                self.emit(0x44, d);
            }
            (0x34, [9]) => {
                let mut value = vec![9];
                value.extend_from_slice(&self.dvi.flow);
                self.emit(0x44, &value);
            }
            (0x34, [k @ (11 | 13 | 14 | 15 | 21 | 23 | 24 | 25)]) => {
                self.emit(0x44, &[*k, self.dvi.options[*k as usize]])
            }
            (0x34, [k @ (11 | 13 | 14 | 15 | 21 | 23 | 24 | 25), v]) => {
                let valid = match k {
                    13 => true,
                    21 => matches!(v, 0 | 6),
                    24 | 25 => *v == 0,
                    _ => *v < 2,
                };
                if valid {
                    if self.dvi.options[*k as usize] != *v {
                        // [MODEL FT-01] Discard partial progress in the
                        // direction being reformatted. A rate change affects both.
                        match *k {
                            11 => self.rx.clear(),
                            15 => self.tx = None,
                            21 => self.cancel_transport(),
                            _ => {}
                        }
                    }
                    self.dvi.options[*k as usize] = *v;
                    self.emit(0x44, d);
                } else {
                    self.nak(cmd, 7);
                }
            }
            (0x10 | 0x11, _) => {
                if self.dvi.enabled != 1 {
                    self.nak(cmd, 7);
                    return;
                }
                let remote_header = self.dvi.options[23] != 0;
                if d.len() < 4 + usize::from(remote_header) {
                    self.nak(cmd, 5);
                    return;
                }
                if remote_header && d[0] > 1 {
                    self.nak(cmd, 7);
                    return;
                }
                let bytes = &d[usize::from(remote_header)..];
                let identifier = id(bytes);
                let Some(addr) = Address::new(identifier, identifier > 0x7ff) else {
                    self.nak(cmd, 7);
                    return;
                };
                let data = &bytes[4..];
                let accepted = if remote_header && d[0] == 1 {
                    if data.len() <= 8 {
                        self.queue(
                            Frame::remote(addr.id, addr.extended, data.len() as u8).unwrap(),
                        );
                        true
                    } else {
                        false
                    }
                } else {
                    self.transmit(addr, data, self.dvi.options[15] != 0)
                };
                if accepted {
                    self.emit(cmd + 16, &[0])
                } else {
                    self.nak(cmd, 7)
                }
            }
            (_, []) => self.nak(cmd, 5),
            (0x22 | 0x31 | 0x34, _) => self.nak(cmd, 6),
            _ => self.nak(cmd, 1),
        }
    }
    /// Legacy FT network data. `first` is the original CAN frame in raw
    /// or single-frame mode, or the first frame of a completed ISO-TP PDU.
    pub(super) fn dvi_receive(&mut self, first: Frame, assembled: Option<&[u8]>) {
        // [UNIMPLEMENTED FT-05] Legacy 08/09 data output only. The newer
        // 06 receive metadata, including remote frames, is not implemented.
        if first.is_remote() {
            return;
        }
        // [MODEL FT-08] The observed FT retains PCI. Single frames keep
        // their actual DLC and padding. Multi-frame replies keep only the
        // first two PCI bytes and the complete, unpadded application data.
        let mut packet = first.id().to_be_bytes().to_vec();
        if let Some(payload) = assembled {
            packet.extend_from_slice(&first.data()[..2]);
            packet.extend_from_slice(payload);
        } else {
            packet.extend_from_slice(first.data());
        }
        // Length covers the CAN ID and retained PCI as well as the data.
        self.emit(if packet.len() > 255 { 9 } else { 8 }, &packet);
    }
}
