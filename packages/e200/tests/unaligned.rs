//! e200z0RM tables 5-13 and 6-10. Synthetic bus, no image dependencies.
use Width::*;
use e200::{Access, Bus, BusFault, Exception, FaultKind, Processor, Registers, Width};

#[derive(Default)]
struct Device {
    instruction: u32,
    calls: Vec<(Access, u32, Width, u32)>,
    fault: Option<u32>,
}
impl Bus for Device {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        Ok(if a & 2 == 0 {
            (self.instruction >> 16) as u16
        } else {
            self.instruction as u16
        })
    }
    fn read(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        self.calls.push((Access::Read, a, w, 0));
        if self.fault == Some(a) {
            return Err(BusFault {
                access: Access::Read,
                address: a,
                width: w,
                kind: FaultKind::TransferError,
            });
        }
        let mut v = 0;
        for n in 0..w as u32 {
            v = (v << 8) | (a.wrapping_add(n) & 255)
        }
        Ok(v)
    }
    fn write(&mut self, a: u32, w: Width, v: u32) -> Result<(), BusFault> {
        self.calls.push((Access::Write, a, w, v));
        if self.fault == Some(a) {
            return Err(BusFault {
                access: Access::Write,
                address: a,
                width: w,
                kind: FaultKind::TransferError,
            });
        }
        Ok(())
    }
}

#[test]
fn scalar_word_uses_only_the_active_lanes_in_big_endian_order() {
    for (offset, expected) in [
        (0, vec![(Word, 0x12345678)]),
        (1, vec![(Three, 0x123456), (Byte, 0x78)]),
        (2, vec![(Half, 0x1234), (Half, 0x5678)]),
        (3, vec![(Byte, 0x12), (Three, 0x345678)]),
    ] {
        let mut cpu = Processor::new(0);
        let mut bus = Device {
            instruction: 0x54830000,
            ..Default::default()
        };
        cpu.regs.gpr[3] = 0x100 + offset;
        cpu.regs.gpr[4] = 0x12345678;
        cpu.step(&mut bus).unwrap();
        assert_eq!(bus.calls.len(), expected.len());
        for (i, (w, v)) in expected.into_iter().enumerate() {
            assert_eq!(
                bus.calls[i],
                (
                    Access::Write,
                    if i == 0 { 0x100 + offset } else { 0x104 },
                    w,
                    v
                )
            );
        }
        let writes = std::mem::take(&mut bus.calls);
        bus.instruction = 0x50830000;
        cpu.step(&mut bus).unwrap();
        assert_eq!(bus.calls.len(), writes.len());
        for (i, (_, a, w, _)) in writes.into_iter().enumerate() {
            assert_eq!(bus.calls[i], (Access::Read, a, w, 0))
        }
        assert_eq!(cpu.regs.gpr[4], 0x00010203 + offset * 0x01010101)
    }
}

#[test]
fn halfword_at_last_byte_wraps_and_sign_extension_occurs_after_assembly() {
    let mut cpu = Processor::new(0);
    let mut bus = Device {
        instruction: 0x58830000,
        ..Default::default()
    };
    cpu.regs.gpr[3] = u32::MAX;
    cpu.step(&mut bus).unwrap();
    assert_eq!(
        bus.calls,
        [
            (Access::Read, u32::MAX, Byte, 0),
            (Access::Read, 0, Byte, 0)
        ]
    );
    assert_eq!(cpu.regs.gpr[4], 0xff00);
    bus.instruction = 0x38830000;
    cpu.step(&mut bus).unwrap();
    assert_eq!(cpu.regs.gpr[4], 0xffffff00);
    bus.calls.clear();
    cpu.regs.gpr[3] = 1;
    cpu.step(&mut bus).unwrap();
    assert_eq!(bus.calls, [(Access::Read, 1, Half, 0)]);
    assert_eq!(cpu.regs.gpr[4], 0x0102)
}

#[test]
fn failure_on_each_beat_preserves_committed_prefix_and_destination_registers() {
    for load in [false, true] {
        for bad in [0x101, 0x104] {
            let mut cpu = Processor::new(0);
            cpu.regs.msr = Registers::EXTERNAL_ENABLE;
            cpu.regs.gpr[3] = 0x100;
            cpu.regs.gpr[4] = 0x12345678;
            let mut bus = Device {
                instruction: if load { 0x18830201 } else { 0x18830601 },
                fault: Some(bad),
                ..Default::default()
            };
            let entry = cpu.step_event(&mut bus).unwrap().unwrap();
            assert_eq!(entry.kind, Exception::DataStorage);
            assert_eq!(cpu.retired, 0);
            assert_eq!(cpu.regs.dear, bad);
            assert_eq!(bus.calls.len(), if bad == 0x101 { 1 } else { 2 });
            assert_eq!(cpu.regs.gpr[3], 0x100);
            assert_eq!(cpu.regs.gpr[4], 0x12345678);
            if !load {
                assert_eq!(bus.calls[0], (Access::Write, 0x101, Three, 0x123456))
            }
        }
    }
}

#[test]
fn multiple_alignment_fault_is_precise_even_when_external_interrupts_are_disabled() {
    for (code, store) in [(8, false), (9, true)] {
        for msr in [
            0,
            0x29202,
            Registers::EXTERNAL_ENABLE | Registers::MACHINE_CHECK_ENABLE | 2,
        ] {
            let mut cpu = Processor::new(0x100);
            cpu.regs.gpr[3] = 0xfff1;
            cpu.regs.gpr[28] = 77;
            cpu.regs.ivpr = 0x84000;
            cpu.regs.msr = msr;
            cpu.regs.mcsr = 8;
            let mut bus = Device {
                instruction: 0x18000000 | 28 << 21 | 3 << 16 | code << 8 | 2,
                ..Default::default()
            };
            let entry = cpu.step_event(&mut bus).unwrap().unwrap();
            assert_eq!(entry.kind, Exception::Alignment);
            assert_eq!(entry.vector, 0x84050);
            assert_eq!((cpu.retired, cpu.regs.srr0, cpu.regs.srr1), (0, 0x100, msr));
            assert_eq!(cpu.regs.dear, 0xfff3);
            assert_eq!(cpu.regs.mcsr, 8);
            assert_eq!(cpu.regs.gpr[28], 77);
            assert_eq!(cpu.regs.esr, 0x20 | if store { 0x800000 } else { 0 });
            assert_eq!(cpu.regs.msr, msr & 0x21202);
            assert!(bus.calls.is_empty())
        }
    }
}
