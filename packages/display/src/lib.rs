//! Passive display scanout. No guest writes, UI runtime or firmware metadata.
mod compositor;
pub use compositor::render;

pub trait Scanout {
    /// Read a stored DCU register relative to its base, without side effects.
    fn register(&self, offset: u32) -> u32;
    /// Contiguous bytes beginning at the specified physical address.
    fn pixels(&self, address: u32) -> Option<&[u8]>;
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub layers: u8,
    pub skipped: u8,
    pub non_background: usize,
}
impl Framebuffer {
    /// [OBSERVER LCD-02] Host criterion only. Never used by hardware.
    pub fn populated(&self) -> bool {
        self.layers > 0 && self.non_background * 100 >= self.width * self.height
    }
}
