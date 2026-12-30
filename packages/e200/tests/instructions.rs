use e200::{Access, Bus, BusFault, FaultKind, Processor, Registers, StepError, Width};

struct Ram([u8; 64]);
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
    fn fetch16(&self, a: u32) -> Result<u16, BusFault> {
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
fn run(cpu: &mut Processor, word: u32) {
    let mut mem = Ram([0; 64]);
    let w = if word > 65535 {
        Width::Word
    } else {
        Width::Half
    };
    mem.write(cpu.regs.pc, w, word).unwrap();
    cpu.step(&mut mem).unwrap();
}
#[test]
fn mixed_width_and_relative_branch() {
    let mut m = Ram([0; 64]);
    m.write(8, Width::Half, 0x48f3).unwrap(); // se_li r3,15
    m.write(10, Width::Word, 0x1c83ffff).unwrap(); // e_add16i r4,r3,-1
    m.write(14, Width::Half, 0xe8fd).unwrap(); // back six bytes
    let mut cpu = Processor::new(8);
    for _ in 0..3 {
        cpu.step(&mut m).unwrap()
    }
    assert_eq!((cpu.regs.gpr[3], cpu.regs.gpr[4], cpu.regs.pc), (15, 14, 8));
}
#[test]
fn signed_shift_preserves_xer_and_records_lost_bits() {
    let mut cpu = Processor::new(0);
    cpu.regs.xer = 0x80000000;
    cpu.regs.gpr[3] = (-5i32) as u32;
    run(&mut cpu, 0x6a13);
    assert_eq!(cpu.regs.gpr[3], (-3i32) as u32);
    assert_eq!(cpu.regs.xer, 0xa0000000);
    run(&mut cpu, 0x2a03);
    assert_eq!(cpu.regs.cr >> 28, 9);
}
#[test]
fn high_register_bank_and_zero_mask() {
    let mut cpu = Processor::new(0);
    run(&mut cpu, 0x2c0f); // low mask size zero means 32 bits
    assert_eq!(cpu.regs.gpr[31], u32::MAX);
    run(&mut cpu, 0x200f);
    assert_eq!(cpu.regs.gpr[31], 0);
    run(&mut cpu, 0x660f);
    assert_eq!(cpu.regs.cr >> 28, 2);
}
#[test]
fn indexed_byte_store_and_load_word_use_big_endian() {
    let mut cpu = Processor::new(0);
    let mut ram = Ram([0; 64]);
    ram.write(0, Width::Word, 0x7c6429ae).unwrap(); // stbx r3,r4,r5
    ram.write(4, Width::Word, 0x50c00020).unwrap(); // e_lwz r6,32(0)
    cpu.regs.gpr[0] = 999;
    cpu.regs.gpr[3] = 0xabc;
    cpu.regs.gpr[4] = 32;
    cpu.regs.gpr[5] = 1;
    cpu.step(&mut ram).unwrap();
    cpu.step(&mut ram).unwrap();
    assert_eq!(cpu.regs.gpr[6], 0x00bc0000);
}
#[test]
fn lr_branch_captures_old_target_before_link() {
    let mut cpu = Processor::new(4);
    cpu.regs.lr = 27;
    run(&mut cpu, 5);
    assert_eq!((cpu.regs.pc, cpu.regs.lr), (26, 6));
}
#[test]
fn failed_update_load_does_not_retire_or_modify_base() {
    let mut cpu = Processor::new(0);
    let mut m = Ram([0; 64]);
    m.write(0, Width::Word, 0x18640204).unwrap();
    cpu.regs.gpr[4] = 60;
    assert!(matches!(
        cpu.step(&mut m),
        Err(StepError::Bus(BusFault { address: 64, .. }))
    ));
    assert_eq!((cpu.regs.pc, cpu.regs.gpr[4], cpu.retired), (0, 60, 0));
}
#[test]
fn unsupported_word_and_truncated_fetch_stop_at_instruction() {
    let mut cpu = Processor::new(62);
    let mut m = Ram([0; 64]);
    // A decoder gap must remain distinct from the defined se_illegal.
    m.write(62, Width::Half, 0x000a).unwrap();
    assert!(matches!(
        cpu.step(&mut m),
        Err(StepError::UnknownInstruction { bytes: 2, .. })
    ));
    m.write(62, Width::Half, 0x1800).unwrap();
    assert!(matches!(
        cpu.step(&mut m),
        Err(StepError::Bus(BusFault {
            address: 64,
            access: Access::Fetch,
            ..
        }))
    ));
    assert_eq!(cpu.regs.pc, 62);
    assert_eq!(cpu.retired, 0);
}
#[test]
fn interrupt_entry_and_rfi_restore_state() {
    let mut cpu = Processor::new(14);
    cpu.regs.msr = Registers::EXTERNAL_ENABLE;
    cpu.external_interrupt(7);
    assert_eq!(cpu.regs.pc, 0x81c);
    assert_eq!(cpu.regs.msr, 0);
    let mut m = Ram([0; 64]);
    m.write(0, Width::Half, 8).unwrap();
    cpu.regs.pc = 0;
    cpu.step(&mut m).unwrap();
    assert_eq!(cpu.regs.pc, 14);
    assert_eq!(cpu.regs.msr, Registers::EXTERNAL_ENABLE);
}

#[test]
fn software_vector_entry_uses_the_common_offset_and_saves_the_interrupted_pc() {
    let mut cpu = Processor::new(0x10202);
    cpu.regs.ivpr = 0x80000;
    cpu.regs.msr = Registers::EXTERNAL_ENABLE | Registers::PROBLEM_STATE | 2;
    cpu.software_vectored_interrupt();
    assert_eq!(cpu.regs.pc, 0x80040);
    assert_eq!(cpu.regs.msr, 2);
    assert_eq!(cpu.regs.srr0, 0x10202);
    assert_eq!(
        cpu.regs.srr1,
        Registers::EXTERNAL_ENABLE | Registers::PROBLEM_STATE | 2
    );
}

#[test]
fn cached_execution_observes_guest_stores_and_instruction_length_changes() {
    let mut m = Ram([0; 64]);
    let mut cpu = Processor::new(16);
    let mut cache = e200::DecodeCache::default();
    m.write(16, Width::Word, 0x1c830001).unwrap(); // e_add16i r4,r3,1
    cpu.step_cached(&mut m, &mut cache).unwrap();
    assert_eq!(cpu.regs.gpr[4], 1);
    // Rewrite only the trailing halfword and repeat at the same PC.
    m.write(18, Width::Half, 3).unwrap();
    cpu.regs.pc = 16;
    cpu.step_cached(&mut m, &mut cache).unwrap();
    assert_eq!(cpu.regs.gpr[4], 3);
    // Guest e_stw replaces the previous long instruction by a pair of
    // short instructions. Each next fetch must see the latest bytes.
    m.write(12, Width::Word, 0x54830000).unwrap();
    cpu.regs.pc = 12;
    cpu.regs.gpr[3] = 16;
    cpu.regs.gpr[4] = 0x48f3e8ff;
    cpu.step_cached(&mut m, &mut cache).unwrap();
    cpu.step_cached(&mut m, &mut cache).unwrap();
    assert_eq!((cpu.regs.pc, cpu.regs.gpr[3]), (18, 15));
    cpu.step_cached(&mut m, &mut cache).unwrap();
    assert_eq!(cpu.regs.pc, 16);
    m.write(16, Width::Half, 0x000a).unwrap();
    assert!(matches!(
        cpu.step_cached(&mut m, &mut cache),
        Err(StepError::UnknownInstruction {
            bits: 0x000a,
            bytes: 2
        })
    ));
    assert_eq!(cpu.regs.pc, 16)
}
#[test]
fn a_cache_hit_still_fetches_both_halves_and_propagates_bus_termination() {
    use std::cell::Cell;
    struct Port {
        reads: Cell<u32>,
        fail: bool,
    }
    impl Bus for Port {
        fn fetch16(&self, a: u32) -> Result<u16, BusFault> {
            self.reads.set(self.reads.get() + 1);
            if self.fail && a == 2 {
                return Err(BusFault {
                    address: 2,
                    width: Width::Half,
                    access: Access::Fetch,
                    kind: FaultKind::Unmapped,
                });
            }
            Ok(if a == 0 { 0x1c83 } else { 1 })
        }
        fn read(&mut self, _: u32, _: Width) -> Result<u32, BusFault> {
            unreachable!()
        }
        fn write(&mut self, _: u32, _: Width, _: u32) -> Result<(), BusFault> {
            unreachable!()
        }
    }
    let mut m = Port {
        reads: Cell::new(0),
        fail: false,
    };
    let mut cpu = Processor::new(0);
    let mut cache = e200::DecodeCache::default();
    for _ in 0..2 {
        cpu.regs.pc = 0;
        cpu.step_cached(&mut m, &mut cache).unwrap();
    }
    assert_eq!(m.reads.get(), 4);
    m.fail = true;
    cpu.regs.pc = 0;
    assert!(matches!(
        cpu.step_cached(&mut m, &mut cache),
        Err(StepError::Bus(BusFault { address: 2, .. }))
    ));
    assert_eq!(m.reads.get(), 6);
    assert_eq!(cpu.retired, 2);
    assert_eq!(cpu.regs.pc, 0)
}
