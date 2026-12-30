//! Classic CAN fields and serialization. See Bosch CAN 2.0, part B §3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Identifier,
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    id: u32,
    extended: bool,
    remote: bool,
    dlc: u8,
    bytes: [u8; 8],
}
impl Frame {
    pub fn new(id: u16, data: &[u8]) -> Result<Self, FrameError> {
        Self::data_frame(id.into(), false, data)
    }
    pub fn extended(id: u32, data: &[u8]) -> Result<Self, FrameError> {
        Self::data_frame(id, true, data)
    }
    pub fn remote(id: u32, extended: bool, dlc: u8) -> Result<Self, FrameError> {
        let mut f = Self::data_frame(id, extended, &[])?;
        if dlc > 8 {
            return Err(FrameError::Length);
        }
        f.remote = true;
        f.dlc = dlc;
        Ok(f)
    }
    fn data_frame(id: u32, extended: bool, data: &[u8]) -> Result<Self, FrameError> {
        if id > if extended { 0x1fff_ffff } else { 0x7ff } {
            return Err(FrameError::Identifier);
        }
        // [UNIMPLEMENTED CAN-01] Classic CAN, no CAN FD data phase.
        if data.len() > 8 {
            return Err(FrameError::Length);
        }
        let mut bytes = [0; 8];
        bytes[..data.len()].copy_from_slice(data);
        Ok(Self {
            id,
            extended,
            remote: false,
            dlc: data.len() as u8,
            bytes,
        })
    }
    pub fn id(self) -> u32 {
        self.id
    }
    pub fn dlc(self) -> u8 {
        self.dlc
    }
    pub fn is_extended(self) -> bool {
        self.extended
    }
    pub fn is_remote(self) -> bool {
        self.remote
    }
    pub fn data(&self) -> &[u8] {
        &self.bytes[..if self.remote { 0 } else { self.dlc as usize }]
    }
    pub fn padded(self) -> [u8; 8] {
        self.bytes
    }

    /// Lower keys win. Standard RTR beats extended SRR/IDE for an equal
    /// base ID. Extension bits precede the extended RTR bit.
    pub fn arbitration_key(self) -> u32 {
        let rtr = u32::from(self.remote);
        if self.extended {
            (self.id >> 18) << 21 | 3 << 19 | (self.id & 0x3ffff) << 1 | rtr
        } else {
            self.id << 21 | rtr << 20
        }
    }
    /// Bits from SOF through the seventh EOF bit. The next arbitration
    /// also waits for three bits of intermission.
    pub fn wire_bits(self) -> u16 {
        self.serialize(|_| {}).0
    }
    /// Length through the reserved r0 bit, including any preceding
    /// stuff bits but excluding a following stuff bit. The simulated
    /// transmitter samples the control field after arbitration ends.
    pub fn control_sample(self) -> u16 {
        self.serialize(|_| {}).1
    }
    /// Digital SOF through EOF, with a dominant ACK on the healthy link.
    pub fn wire_levels(self) -> Vec<bool> {
        let mut levels = Vec::with_capacity(165);
        self.serialize(|bit| levels.push(bit));
        levels
    }
    fn serialize(self, emit: impl FnMut(bool)) -> (u16, u16) {
        let mut s = BitCounter {
            emit,
            crc: 0,
            bits: 0,
            last: false,
            run: 0,
        };
        s.field(0, 1);
        if self.extended {
            s.field(self.id >> 18, 11);
            s.field(3, 2); // recessive SRR and IDE
            s.field(self.id, 18);
        } else {
            s.field(self.id, 11);
        }
        s.field(u32::from(self.remote), 1);
        s.field(0, 1); // extended r1 or standard IDE
        let sample = s.bits + 1;
        s.field(0, 1); // r0
        s.field(self.dlc.into(), 4);
        for &byte in self.data() {
            s.field(byte.into(), 8);
        }
        let crc = s.crc;
        for bit in (0..15).rev() {
            s.stuffed(crc >> bit & 1 != 0);
        }
        (s.emit)(true);
        (s.emit)(false);
        for _ in 0..8 {
            (s.emit)(true);
        }
        (s.bits + 10, sample)
    }
}
struct BitCounter<F> {
    emit: F,
    crc: u16,
    bits: u16,
    last: bool,
    run: u8,
}
impl<F: FnMut(bool)> BitCounter<F> {
    fn field(&mut self, data: u32, n: u8) {
        for pos in (0..n).rev() {
            let bit = data >> pos & 1 != 0;
            let feedback = bit ^ (self.crc & 0x4000 != 0);
            self.crc = (self.crc << 1) & 0x7fff;
            if feedback {
                self.crc ^= 0x4599;
            }
            self.stuffed(bit);
        }
    }
    fn stuffed(&mut self, bit: bool) {
        (self.emit)(bit);
        self.bits += 1;
        if bit == self.last {
            self.run += 1
        } else {
            self.run = 1;
        }
        self.last = bit;
        if self.run == 5 {
            self.bits += 1;
            (self.emit)(!bit);
            self.last = !bit;
            self.run = 1;
        }
    }
}
