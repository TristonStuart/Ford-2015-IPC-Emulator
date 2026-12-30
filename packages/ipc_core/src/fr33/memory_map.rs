//! Big-endian storage. MMIO is dispatched separately so observers can
//! inspect stored bytes without invoking guest read side effects.
use e200::{Access, BusFault, FaultKind, Width};
use images::{BOOT_WINDOW_BASE, DATA_SIZE, ImageSet, PBL_SIZE, PROGRAM_SIZE, Slot};
use std::sync::Arc;
#[derive(Clone)]
pub struct Memory {
    boot_rom: Arc<[u8]>,
    ram: Box<[u8]>,
    pixels: Box<[u8]>,
}
impl Memory {
    pub fn initial_program(images: &ImageSet) -> Arc<[u8]> {
        // [ASSUMPTION MEM-01] Missing flash and the short DATA tail read
        // erased. Cold SRAM and graphics RAM start at zero.
        let mut program = vec![0xff; PROGRAM_SIZE];
        if let Some(p) = images.get(Slot::Pbl) {
            program[..PBL_SIZE].copy_from_slice(p)
        }
        if let Some(p) = images.get(Slot::Application) {
            program[PBL_SIZE..].copy_from_slice(p)
        }
        program.into()
    }
    pub fn graphics(images: &ImageSet) -> Arc<[u8]> {
        let mut data = vec![0xff; DATA_SIZE];
        if let Some(p) = images.get(Slot::Graphics) {
            data[..p.len()].copy_from_slice(p)
        }
        data.into()
    }
    pub fn new(images: &ImageSet) -> Self {
        Self {
            // [MODEL MEM-03] Use only supplied bytes. Do not mirror
            // the lower 8 KiB into the unconfirmed upper half.
            boot_rom: images.get(Slot::BootRom).unwrap_or_default().into(),
            ram: vec![0; 49152].into(),
            pixels: vec![0; 0x28000].into(),
        }
    }
    /// Return the available suffix of SRAM. A caller still checks every
    /// requested byte lane, including at the last address of the array.
    #[inline(always)]
    pub(super) fn main_ram(&self, address: u32) -> Option<&[u8]> {
        let offset = address.wrapping_sub(0x4000_0000) as usize;
        (offset < self.ram.len()).then(|| &self.ram[offset..])
    }
    // [MODEL QSPI-01] Direct byte storage is passive here. Board timing
    // admits CPU and DMA requests through the QuadSPI AHB engine first.
    #[inline(always)]
    pub fn region(&self, a: u32) -> Option<&[u8]> {
        Some(match a {
            BOOT_WINDOW_BASE..=u32::MAX => self
                .boot_rom
                .get((a - BOOT_WINDOW_BASE) as usize..)
                .filter(|b| !b.is_empty())?,
            0x60000000..=0x60027fff => &self.pixels[(a - 0x60000000) as usize..],
            _ => return self.main_ram(a),
        })
    }
    #[inline(always)]
    pub fn peek(&self, a: u32, width: Width) -> Option<u32> {
        Self::value(self.region(a)?, width)
    }
    #[inline(always)]
    pub(super) fn value(region: &[u8], width: Width) -> Option<u32> {
        let slice = region.get(..width as usize)?;
        Some(match width {
            Width::Byte => slice[0] as u32,
            Width::Half => u16::from_be_bytes(slice.try_into().unwrap()) as u32,
            Width::Three => u32::from_be_bytes([0, slice[0], slice[1], slice[2]]),
            Width::Word => u32::from_be_bytes(slice.try_into().unwrap()),
        })
    }
    #[inline(always)]
    pub fn fetch(&self, a: u32, code: &[u8]) -> Result<u16, BusFault> {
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
            0..=0xffffe => &code[a as usize..],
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
        // [UNIMPLEMENTED MEM-02] Direct stores while serial mode is off
        // are not characterized here. Active writes use the bus error path.
        let bytes = match a {
            0x40000000..=0x4000bfff => &mut self.ram[(a - 0x40000000) as usize..],
            0x60000000..=0x60027fff => &mut self.pixels[(a - 0x60000000) as usize..],
            _ if a >= BOOT_WINDOW_BASE
                || (0x8000_0000..=0x80ff_ffff).contains(&a)
                || self.region(a).is_some() =>
            {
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
