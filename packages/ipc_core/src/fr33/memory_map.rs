//! Big-endian storage. MMIO is dispatched separately so observers can
//! inspect stored bytes without invoking guest read side effects.
use e200::{Access, BusFault, FaultKind, Width};
use images::{
    BOOT_WINDOW_BASE, DATA_FLASH_SIZE, DATA_SIZE, ImageSet, PBL_SIZE, PROGRAM_SIZE, Slot,
};
use std::sync::Arc;
#[derive(Clone)]
pub struct Memory {
    program: Arc<[u8]>,
    boot_rom: Arc<[u8]>,
    data: Arc<[u8]>,
    data_flash: Arc<[u8]>,
    ram: Box<[u8]>,
    pixels: Box<[u8]>,
}
impl Memory {
    pub fn new(images: &ImageSet) -> Self {
        // [ASSUMPTION MEM-01] Missing flash and the short DATA tail read
        // erased. Cold SRAM and graphics RAM start at zero.
        let mut program = vec![0xff; PROGRAM_SIZE];
        if let Some(p) = images.get(Slot::Pbl) {
            program[..PBL_SIZE].copy_from_slice(p)
        }
        if let Some(p) = images.get(Slot::Application) {
            program[PBL_SIZE..].copy_from_slice(p)
        }
        let mut data = vec![0xff; DATA_SIZE];
        if let Some(p) = images.get(Slot::Graphics) {
            data[..p.len()].copy_from_slice(p)
        }
        let mut data_flash = vec![0xff; DATA_FLASH_SIZE];
        if let Some(p) = images.get(Slot::DataFlash) {
            data_flash.copy_from_slice(p)
        }
        Self {
            program: program.into(),
            // [MODEL MEM-03] Use only supplied bytes. Do not mirror
            // the lower 8 KiB into the unconfirmed upper half.
            boot_rom: images.get(Slot::BootRom).unwrap_or_default().into(),
            data: data.into(),
            data_flash: data_flash.into(),
            ram: vec![0; 49152].into(),
            pixels: vec![0; 0x28000].into(),
        }
    }
    #[inline]
    pub(super) fn graphics(&self) -> Arc<[u8]> {
        Arc::clone(&self.data)
    }
    // [MODEL QSPI-01] Direct reads of the graphics aperture are zero-wait.
    // IP commands use the same immutable bytes and a separate timed FIFO.
    pub fn region(&self, a: u32) -> Option<&[u8]> {
        Some(match a {
            0..=0xfffff => &self.program[a as usize..],
            BOOT_WINDOW_BASE..=u32::MAX => self
                .boot_rom
                .get((a - BOOT_WINDOW_BASE) as usize..)
                .filter(|b| !b.is_empty())?,
            0x00800000..=0x0080ffff => &self.data_flash[(a - 0x00800000) as usize..],
            0x40000000..=0x4000bfff => &self.ram[(a - 0x40000000) as usize..],
            0x60000000..=0x60027fff => &self.pixels[(a - 0x60000000) as usize..],
            0x80000000..=0x80ffffff => &self.data[(a - 0x80000000) as usize..],
            _ => return None,
        })
    }
    pub fn peek(&self, a: u32, width: Width) -> Option<u32> {
        let slice = self.region(a)?.get(..width as usize)?;
        Some(match width {
            Width::Byte => slice[0] as u32,
            Width::Half => u16::from_be_bytes(slice.try_into().unwrap()) as u32,
            Width::Three => u32::from_be_bytes([0, slice[0], slice[1], slice[2]]),
            Width::Word => u32::from_be_bytes(slice.try_into().unwrap()),
        })
    }
    #[inline]
    pub fn fetch(&self, a: u32) -> Result<u16, BusFault> {
        let fail = |kind| BusFault {
            address: a,
            width: Width::Half,
            access: Access::Fetch,
            kind,
        };
        if a & 1 != 0 {
            return Err(fail(FaultKind::Alignment));
        }
        let slice = match a {
            0..=0xffffe => &self.program[a as usize..],
            BOOT_WINDOW_BASE..=u32::MAX => self
                .region(a)
                .and_then(|b| b.get(..2))
                .ok_or_else(|| fail(FaultKind::MissingImage))?,
            0x40000000..=0x4000bffe => &self.ram[(a - 0x40000000) as usize..],
            _ => return Err(fail(FaultKind::Unmapped)),
        };
        Ok(u16::from_be_bytes([slice[0], slice[1]]))
    }
    pub fn store(&mut self, a: u32, width: Width, v: u32) -> Result<(), BusFault> {
        let fail = |kind| BusFault {
            address: a,
            width,
            access: Access::Write,
            kind,
        };
        // [UNIMPLEMENTED MEM-02] Persistent flash controller mutations are not
        // modeled in this milestone. A stop here is a coverage gap.
        let bytes = match a {
            0x40000000..=0x4000bfff => &mut self.ram[(a - 0x40000000) as usize..],
            0x60000000..=0x60027fff => &mut self.pixels[(a - 0x60000000) as usize..],
            _ if a >= BOOT_WINDOW_BASE || self.region(a).is_some() => {
                return Err(fail(FaultKind::ReadOnly));
            }
            _ => return Err(fail(FaultKind::Unmapped)),
        };
        let n = width as usize;
        bytes
            .get_mut(..n)
            .ok_or_else(|| fail(FaultKind::Unmapped))?
            .copy_from_slice(&v.to_be_bytes()[4 - n..]);
        Ok(())
    }
    pub fn reset_ram(&mut self) {
        // [ASSUMPTION RESET-01] Functional reset keeps the first 8 KiB on this board model.
        self.ram[8192..].fill(0);
        self.pixels.fill(0);
    }
}
