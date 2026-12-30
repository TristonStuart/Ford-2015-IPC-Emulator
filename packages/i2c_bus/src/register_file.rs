use super::Device;

/// [ASSUMPTION I2C-01] Optional bench fixture. The first byte of
/// each write selects a register. Following accesses wrap at 256.
#[derive(Clone)]
pub struct RegisterFile {
    pub bytes: [u8; 256],
    pointer: u8,
    first: bool,
}
impl RegisterFile {
    pub fn new(bytes: [u8; 256]) -> Self {
        Self {
            bytes,
            pointer: 0,
            first: false,
        }
    }
}
impl Device for RegisterFile {
    fn begin(&mut self, _: u8, read: bool) {
        self.first = !read
    }
    fn write(&mut self, data: u8) -> bool {
        if self.first {
            self.pointer = data;
            self.first = false
        } else {
            self.bytes[self.pointer as usize] = data;
            self.pointer = self.pointer.wrapping_add(1)
        }
        true
    }
    fn read(&mut self) -> u8 {
        let b = self.bytes[self.pointer as usize];
        self.pointer = self.pointer.wrapping_add(1);
        b
    }
}
