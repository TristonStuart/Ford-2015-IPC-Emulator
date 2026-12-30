use e200::Width;

pub(crate) const INTC: u32 = 0xfff48000;
pub(crate) const DCU: u32 = 0xffe7c000;
pub(crate) const PIT: u32 = 0xc3ff0100;
pub(crate) const DMA: u32 = 0xfff44000;
pub(crate) const TCD: u32 = DMA + 0x1000;
pub(crate) const STM: u32 = 0xfff3c000;
pub(crate) const ME: u32 = 0xc3fdc000;
pub(crate) const CGM: u32 = 0xc3fe0000;

#[derive(Clone)]
pub(crate) struct Registers(Box<[u8]>);
impl Registers {
    pub(crate) fn cold() -> Self {
        let mut r = Self(vec![0; 0x280000].into());
        r.set(crate::reset::DES, Width::Half, crate::reset::POR);
        crate::mode_entry::initialize(&mut r);
        crate::flash::initialize(&mut r);
        crate::adc::initialize(&mut r);
        crate::dma::initialize(&mut r);
        crate::spi::initialize(&mut r);
        crate::quadspi::initialize(&mut r);
        crate::i2c::initialize(&mut r);
        crate::linflex::initialize(&mut r);
        r.put(crate::rtc::BASE, 0x80000000);
        crate::flexcan::initialize(&mut r);
        r.put(crate::timers::CONTROL, 2);
        r.put(INTC + 8, 15);
        crate::dcu::initialize(&mut r);
        r
    }
    fn index(addr: u32) -> usize {
        if addr >= 0xffe00000 {
            (addr - 0xffe00000) as usize
        } else {
            (addr - 0xc3f80000) as usize + 0x200000
        }
    }
    pub(crate) fn read(&self, a: u32, w: Width) -> u32 {
        let i = Self::index(a);
        match w {
            Width::Byte => u32::from(self.0[i]),
            Width::Half => u16::from_be_bytes([self.0[i], self.0[i + 1]]) as u32,
            Width::Three => u32::from_be_bytes([0, self.0[i], self.0[i + 1], self.0[i + 2]]),
            Width::Word => u32::from_be_bytes(self.0[i..i + 4].try_into().unwrap()),
        }
    }
    pub(crate) fn set(&mut self, a: u32, w: Width, v: u32) {
        let i = Self::index(a);
        let n = w as usize;
        self.0[i..i + n].copy_from_slice(&v.to_be_bytes()[4 - n..]);
    }
    pub(crate) fn copy_panel(&self, into: &mut [u8; 0x4000]) {
        let at = Self::index(DCU);
        into.copy_from_slice(&self.0[at..at + 0x4000]);
    }
    pub(crate) fn word(&self, a: u32) -> u32 {
        self.read(a, Width::Word)
    }
    pub(crate) fn half(&self, a: u32) -> u32 {
        self.read(a, Width::Half)
    }
    pub(crate) fn put(&mut self, a: u32, v: u32) {
        self.set(a, Width::Word, v)
    }
}
