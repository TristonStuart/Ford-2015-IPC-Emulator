//! Passive display scanout. No guest writes, UI runtime or firmware metadata.
mod blend;
mod compositor;
mod panel;
pub use compositor::render;

pub trait Scanout {
    /// Read a stored DCU register relative to its base, without side effects.
    fn register(&self, offset: u32) -> u32;
    /// Per-frame validation from the controller. Set bits suppress the
    /// corresponding layers even if an earlier status interrupt was cleared.
    fn invalid_layers(&self) -> u16 {
        0
    }
    /// Blink phase and geometry belong to the controller, not the wall clock.
    fn cursor_visible(&self) -> bool {
        true
    }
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
