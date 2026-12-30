//! Synthetic precise error responses, independent of any MCU address map.
use e200::{Access, Bus, BusFault, Exception, FaultKind, Processor, Registers, StepError, Width};

const PC: u32 = 0x3456;
const TABLE: u32 = 0x1_0000;
const DATA: u32 = 0x2340;
const ME: u32 = Registers::MACHINE_CHECK_ENABLE;
const EE: u32 = Registers::EXTERNAL_ENABLE;
struct Device {
    insn: u32,
    fetch_error: bool,
}
fn fault(access: Access) -> BusFault {
    let fetch = access == Access::Fetch;
    BusFault {
        access,
        address: if fetch { PC } else { DATA },
        width: if fetch { Width::Half } else { Width::Word },
        kind: FaultKind::TransferError,
    }
}
impl Bus for Device {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        if self.fetch_error {
            return Err(fault(Access::Fetch));
        }
        Ok(if a & 3 == 2 && a == PC || a & 3 == 0 && a != PC + 2 {
            (self.insn >> 16) as u16
        } else {
            self.insn as u16
        })
    }
    fn read(&mut self, a: u32, _: Width) -> Result<u32, BusFault> {
        assert_eq!(a, DATA);
        Err(fault(Access::Read))
    }
    fn write(&mut self, a: u32, _: Width, _: u32) -> Result<(), BusFault> {
        assert_eq!(a, DATA);
        Err(fault(Access::Write))
    }
}
fn problem(access: Access, msr: u32) -> (Processor, Device) {
    let mut cpu = Processor::new(PC);
    cpu.regs.ivpr = TABLE;
    cpu.regs.msr = msr;
    cpu.regs.gpr[3] = DATA;
    cpu.regs.gpr[4] = 0x1111;
    let insn = if access == Access::Write {
        0x54830000
    } else {
        0x50830000
    };
    (
        cpu,
        Device {
            insn,
            fetch_error: access == Access::Fetch,
        },
    )
}
fn handler(cpu: &mut Processor, op: u32) {
    let mut d = Device {
        insn: if op < 65536 { op << 16 } else { op },
        fetch_error: false,
    };
    cpu.step(&mut d).unwrap();
}
#[test]
fn precise_storage_exception_precedes_machine_check_and_preserves_failed_destination() {
    for (access, syndrome) in [(Access::Read, 0x21), (Access::Write, 0x800021)] {
        let (mut cpu, mut bus) = problem(access, EE | ME | 2);
        let entry = cpu.step_event(&mut bus).unwrap().unwrap();
        assert_eq!(
            (entry.kind, entry.fault, entry.pc),
            (Exception::DataStorage, Some(fault(access)), PC)
        );
        assert_eq!((cpu.regs.pc, cpu.retired), (TABLE + 0x20, 0));
        assert_eq!((cpu.regs.dear, cpu.regs.esr), (DATA, syndrome));
        assert_eq!(
            (cpu.regs.srr0, cpu.regs.srr1, cpu.regs.msr),
            (PC, EE | ME | 2, ME | 2)
        );
        assert_eq!(cpu.regs.gpr[4], 0x1111);
        handler(&mut cpu, 8);
        assert_eq!((cpu.regs.pc, cpu.regs.msr), (PC, EE | ME | 2));
    }
}
#[test]
fn fetch_uses_instruction_vector_and_preserves_dear() {
    let (mut cpu, mut d) = problem(Access::Fetch, EE);
    cpu.regs.dear = 0x1234;
    let entry = cpu.step_event(&mut d).unwrap().unwrap();
    assert_eq!(
        (entry.kind, entry.vector),
        (Exception::InstructionStorage, TABLE + 0x30)
    );
    assert_eq!((cpu.regs.dear, cpu.regs.esr), (0x1234, 0x21));
}
fn spr(number: u32, write: bool) -> u32 {
    0x7c8002a6 | ((number & 31) << 16) | ((number >> 5) << 11) | if write { 0x100 } else { 0 }
}
#[test]
fn machine_check_saves_critical_state_and_mcsr_clears_only_written_ones() {
    for (access, bit) in [(Access::Read, 8), (Access::Write, 4), (Access::Fetch, 16)] {
        let (mut cpu, mut d) = problem(access, ME | 2);
        cpu.regs.mcsr = 0x80000000;
        let entry = cpu.step_event(&mut d).unwrap().unwrap();
        assert_eq!(
            (entry.kind, entry.vector),
            (Exception::MachineCheck, TABLE + 0x10)
        );
        assert_eq!(
            (cpu.regs.csrr0, cpu.regs.csrr1, cpu.regs.msr),
            (PC, ME | 2, 0)
        );
        handler(&mut cpu, spr(572, false));
        assert_eq!(cpu.regs.gpr[4], 0x80000000 | bit);
        cpu.regs.gpr[4] = bit;
        handler(&mut cpu, spr(572, true));
        assert_eq!(cpu.regs.mcsr, 0x80000000);
        handler(&mut cpu, 9);
        assert_eq!((cpu.regs.pc, cpu.regs.msr), (PC, ME | 2));
    }
}
#[test]
fn double_fault_latches_checkstop_without_retiring_or_overwriting_critical_save() {
    let (mut cpu, mut d) = problem(Access::Read, ME);
    cpu.step(&mut d).unwrap();
    d.fetch_error = true;
    for _ in 0..2 {
        assert_eq!(
            cpu.step(&mut d),
            Err(StepError::Checkstop(fault(Access::Fetch)))
        );
        assert_eq!(
            (cpu.retired, cpu.regs.pc, cpu.regs.csrr0),
            (0, TABLE + 0x10, PC)
        );
    }
}

#[test]
fn functional_core_reset_releases_checkstop_but_retains_unaffected_registers() {
    let (mut cpu, mut bus) = problem(Access::Read, 0);
    assert!(matches!(
        cpu.step_event(&mut bus),
        Err(e200::StepError::Checkstop(_))
    ));
    cpu.regs.gpr[9] = 0x12345678;
    cpu.regs.lr = 0x2222;
    cpu.regs.ctr = 83;
    cpu.regs.cr = 0x9910;
    cpu.regs.csrr0 = 0x8836;
    cpu.regs.csrr1 = 0x8813;
    cpu.regs.srr0 = 0x8862;
    cpu.regs.srr1 = 0x9123;
    cpu.regs.dear = 0x80000004;
    cpu.regs.xer = u32::MAX;
    cpu.regs.mcsr = u32::MAX;
    cpu.regs.esr = u32::MAX;
    cpu.regs.msr = u32::MAX;
    let mut expected = cpu.regs.clone();
    expected.pc = 0x100;
    expected.xer = 0;
    expected.msr = 0;
    expected.esr = 0;
    expected.mcsr = 0;
    cpu.functional_reset(0x100);
    assert_eq!(cpu.regs, expected);
    assert!(cpu.checkstop().is_none());
}

#[test]
fn machine_check_keeps_debug_only_with_separate_debug_resources_and_no_clear_bit() {
    let de = 1 << 9;
    for (hid0, expected) in [(0, 0), (0x100, de), (0x300, 0)] {
        let (mut cpu, mut dev) = problem(Access::Read, ME | de);
        cpu.regs.hid0 = hid0;
        let fault = cpu.step_event(&mut dev).unwrap().unwrap();
        assert_eq!(fault.kind, Exception::MachineCheck);
        assert_eq!(cpu.regs.msr, expected);
        assert_eq!(cpu.regs.csrr1, ME | de);
    }
}
