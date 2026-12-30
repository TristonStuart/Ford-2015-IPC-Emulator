//! ELM-compatible text front end. Adapter identity is deliberately virtual.
//! No ECU data are returned by the command parser itself.
use super::{Adapter, Address};
use can::Frame;

#[derive(Clone)]
pub(super) struct Settings {
    pub auto: bool,
    echo: bool,
    lf: bool,
    spaces: bool,
    headers: bool,
    display_len: bool,
    receive: bool,
    protocol: u8,
    header: Address,
    filter: Option<Address>,
    timeout: u64,
    last: String,
    flow_enabled: bool,
    flow_header: Option<Address>,
    pub flow: Vec<u8>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            auto: true,
            echo: true,
            lf: false,
            spaces: true,
            headers: false,
            display_len: false,
            receive: true,
            protocol: 6,
            header: Address {
                id: 0x7df,
                extended: false,
            },
            filter: None,
            timeout: 200,
            last: String::new(),
            flow_enabled: true,
            flow_header: None,
            flow: vec![0x30, 0, 0],
        }
    }
}
#[derive(Clone)]
pub(super) struct Query {
    pub until: u64,
    addr: Address,
}
impl Settings {
    pub fn rate(&self) -> u32 {
        if matches!(self.protocol, 8 | 9) {
            250_000
        } else {
            500_000
        }
    }
    pub fn accepts(&self, frame: Frame, rate: u32, pending: Option<&Query>) -> bool {
        let Some(q) = pending else {
            return false;
        };
        if self.rate() != rate {
            return false;
        }
        // [MODEL FT-02] Client-selected receive address, or ordinary
        // 11-bit OBD reply pairing and normal fixed 29-bit addressing.
        // This is receive routing only. No service byte is inspected.
        if let Some(address) = self.filter {
            return address.matches(frame);
        }
        if q.addr.extended != frame.is_extended() {
            return false;
        }
        if q.addr.extended {
            let a = q.addr.id;
            return frame.id() == (a & 0x1fff0000) | ((a & 255) << 8) | ((a >> 8) & 255);
        }
        if q.addr.id == 0x7df {
            (0x7e8..=0x7ef).contains(&frame.id())
        } else {
            frame.id() == q.addr.id + 8
        }
    }
    pub fn flow_id(&self, f: Frame) -> Option<Address> {
        if !self.flow_enabled {
            return None;
        }
        self.flow_header.or_else(|| {
            if self.header.id == 0x7df {
                Address::new(f.id().checked_sub(8)?, false)
            } else {
                Some(self.header)
            }
        })
    }
}
fn parse_address(s: &str) -> Option<Address> {
    if !matches!(s.len(), 3 | 8) {
        return None;
    }
    Address::new(u32::from_str_radix(s, 16).ok()?, s.len() == 8)
}
fn hex(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
impl Adapter {
    pub(super) fn elm_byte(&mut self, b: u8) {
        match b {
            b'\n' => {}
            b'\r' => {
                let bytes = std::mem::take(&mut self.line);
                if std::mem::take(&mut self.bad_line) {
                    self.answer_elm("?");
                    return;
                }
                if self.elm.echo && !bytes.is_empty() {
                    self.output.extend_from_slice(&bytes);
                    self.break_line();
                }
                let mut s: String = bytes
                    .into_iter()
                    .filter(|v| !v.is_ascii_whitespace())
                    .map(|v| char::from(v.to_ascii_uppercase()))
                    .collect();
                if s.is_empty() {
                    s.clone_from(&self.elm.last)
                } else {
                    self.elm.last.clone_from(&s)
                }
                self.elm_command(&s)
            }
            0xda if self.line == [0x25, 0] && !self.bad_line => {
                self.reset();
                self.answer_elm("ELM327 v1.4");
            }
            // [RESTRICTION FT-03] Bound an unterminated text command to
            // 16 KiB. Discard the whole malformed line through its CR.
            _ if !b.is_ascii() || self.line.len() >= 16384 => self.bad_line = true,
            _ => self.line.push(b),
        }
    }
    fn break_line(&mut self) {
        self.output.push(13);
        if self.elm.lf {
            self.output.push(10)
        }
    }
    pub(super) fn answer_elm(&mut self, s: &str) {
        self.output.extend_from_slice(s.as_bytes());
        self.break_line();
        self.break_line();
        self.output.push(b'>');
    }
    fn elm_command(&mut self, s: &str) {
        if matches!(s, "ATZ" | "ATWS" | "ATD") {
            self.reset();
            self.answer_elm(if s == "ATD" { "OK" } else { "ELM327 v1.4" });
            return;
        }
        if self.pending.is_some() {
            self.answer_elm("BUS BUSY");
            return;
        }
        let mut answer = "OK";
        match s {
            "ATI" => answer = "ELM327 v1.4",
            "AT@1" | "DXI" => answer = "OBDX Pro FT (FR33 Virtual)",
            "ATRV" => answer = "12.6V",
            "ATDP" => {
                answer = match self.elm.protocol {
                    7 => "ISO 15765-4 (CAN 29/500)",
                    8 => "ISO 15765-4 (CAN 11/250)",
                    9 => "ISO 15765-4 (CAN 29/250)",
                    _ => "ISO 15765-4 (CAN 11/500)",
                }
            }
            "ATDPN" => {
                self.answer_elm(&self.elm.protocol.to_string());
                return;
            }
            "ATCRA" | "ATAR" => self.elm.filter = None,
            "DXDP1" => {
                self.binary = true;
                self.dvi = Default::default();
            }
            "ATE0" | "ATE1" => self.elm.echo = s.ends_with('1'),
            "ATL0" | "ATL1" => self.elm.lf = s.ends_with('1'),
            "ATS0" | "ATS1" => self.elm.spaces = s.ends_with('1'),
            "ATH0" | "ATH1" => self.elm.headers = s.ends_with('1'),
            "ATD0" | "ATD1" => self.elm.display_len = s.ends_with('1'),
            "ATR0" | "ATR1" => self.elm.receive = s.ends_with('1'),
            "ATCAF0" | "ATCAF1" => self.elm.auto = s.ends_with('1'),
            "ATCFC0" | "ATCFC1" => self.elm.flow_enabled = s.ends_with('1'),
            "ATFCSM0" => {
                self.elm.flow_header = None;
                self.elm.flow = vec![0x30, 0, 0];
            }
            "ATFCSM1" => self.elm.flow_enabled = true,
            "ATPC" => {
                self.cancel_transport();
            }
            t if t.starts_with("ATSP") || t.starts_with("ATTP") => {
                match t[4..].trim_start_matches('A') {
                    "0" | "6" => self.elm.protocol = 6,
                    "7" | "8" | "9" => self.elm.protocol = t.as_bytes()[t.len() - 1] - b'0',
                    _ => answer = "?",
                }
            }
            t if t.starts_with("ATSH") => {
                if let Some(a) = parse_address(&t[4..]) {
                    self.elm.header = a
                } else {
                    answer = "?"
                }
            }
            t if t.starts_with("ATCRA") => {
                if let Some(a) = parse_address(&t[5..]) {
                    self.elm.filter = Some(a)
                } else {
                    answer = "?"
                }
            }
            t if t.starts_with("ATFCSH") => {
                if let Some(a) = parse_address(&t[6..]) {
                    self.elm.flow_header = Some(a)
                } else {
                    answer = "?"
                }
            }
            t if t.starts_with("ATFCSD") => {
                if let Some(flow) = hex(&t[6..]).filter(|x| x.len() <= 8) {
                    self.elm.flow = flow
                } else {
                    answer = "?"
                }
            }
            t if t.starts_with("ATST") && t.len() == 6 => {
                if let Ok(n) = u8::from_str_radix(&t[4..], 16) {
                    self.elm.timeout = if n == 0 { 200 } else { u64::from(n) * 4 }
                } else {
                    answer = "?"
                }
            }
            _ => {
                let value = if s.len() % 2 == 1 && s.ends_with('1') {
                    &s[..s.len() - 1]
                } else {
                    s
                };
                let Some(data) = hex(value) else {
                    self.answer_elm("?");
                    return;
                };
                if !self.transmit(self.elm.header, &data, self.elm.auto) {
                    self.answer_elm("?");
                    return;
                }
                if self.elm.receive {
                    self.pending = Some(Query {
                        until: self.now
                            + if self.tx.is_some() {
                                1000
                            } else {
                                self.elm.timeout
                            },
                        addr: self.elm.header,
                    });
                    return;
                }
            }
        }
        self.answer_elm(answer)
    }
    pub(super) fn elm_receive(&mut self, f: Frame, data: &[u8]) {
        let mut parts = Vec::new();
        if self.elm.headers {
            parts.push(if f.is_extended() {
                format!("{:08X}", f.id())
            } else {
                format!("{:03X}", f.id())
            });
        }
        if self.elm.display_len {
            parts.push(format!("{:X}", data.len()));
        }
        parts.extend(data.iter().map(|b| format!("{b:02X}")));
        self.answer_elm(&parts.join(if self.elm.spaces { " " } else { "" }));
        self.pending = None;
        self.rx.clear();
    }
}
