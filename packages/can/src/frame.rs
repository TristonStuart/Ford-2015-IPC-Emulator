// [UNIMPLEMENTED CAN-01] Standard data frames only in this milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Identifier,
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    id: u16,
    len: u8,
    bytes: [u8; 8],
}
impl Frame {
    pub fn new(id: u16, data: &[u8]) -> Result<Self, FrameError> {
        if id > 0x7ff {
            return Err(FrameError::Identifier);
        }
        if data.len() > 8 {
            return Err(FrameError::Length);
        }
        let mut bytes = [0; 8];
        bytes[..data.len()].copy_from_slice(data);
        Ok(Self {
            id,
            len: data.len() as u8,
            bytes,
        })
    }
    pub fn id(self) -> u16 {
        self.id
    }
    pub fn data(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }
    pub fn padded(self) -> [u8; 8] {
        self.bytes
    }
}
