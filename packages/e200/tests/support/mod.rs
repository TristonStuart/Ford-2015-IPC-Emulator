use e200::{Access, Bus, BusFault, FaultKind, Processor, Width};
pub struct Ram(pub [u8; 64]);
impl Ram {
    fn at(&self, address: u32, width: Width, access: Access) -> Result<usize, BusFault> {
        let start = address as usize;
        if start <= 64 - width as usize {
            Ok(start)
        } else {
            Err(BusFault {
                address,
                width,
                access,
                kind: FaultKind::Unmapped,
            })
        }
    }
}
impl Bus for Ram {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        let i = self.at(a, Width::Half, Access::Fetch)?;
        Ok(u16::from_be_bytes([self.0[i], self.0[i + 1]]))
    }
    fn read(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        let i = self.at(a, w, Access::Read)?;
        Ok(self.0[i..i + w as usize]
            .iter()
            .fold(0u32, |v, &byte| v << 8 | u32::from(byte)))
    }
    fn write(&mut self, a: u32, w: Width, v: u32) -> Result<(), BusFault> {
        let i = self.at(a, w, Access::Write)?;
        self.0[i..i + w as usize].copy_from_slice(&v.to_be_bytes()[4 - w as usize..]);
        Ok(())
    }
}
pub fn run(cpu: &mut Processor, word: u32) {
    let mut mem = Ram([0; 64]);
    let w = if word > 65535 {
        Width::Word
    } else {
        Width::Half
    };
    mem.write(cpu.regs.pc, w, word).unwrap();
    cpu.step(&mut mem).unwrap();
}
