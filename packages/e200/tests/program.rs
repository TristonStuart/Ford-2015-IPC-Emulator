//! Program and system call delivery. The synthetic bus provides only
//! the encoded instruction currently being tested and rejects data access.
use e200::{
    Access, Bus, BusFault, DecodeCache, Exception, FaultKind, Processor, Registers, StepError,
    Width, timing::Pipeline,
};
const START: u32 = 0x102;
const IVPR: u32 = 0x80000;
struct Code {
    at: u32,
    word: u32,
}
impl Code {
    fn at(cpu: &Processor, word: u32) -> Self {
        Self {
            at: cpu.regs.pc,
            word: if word < 65536 { word << 16 } else { word },
        }
    }
}
impl Bus for Code {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        if a == self.at {
            return Ok((self.word >> 16) as u16);
        }
        if a == self.at.wrapping_add(2) {
            return Ok(self.word as u16);
        }
        Err(BusFault {
            address: a,
            access: Access::Fetch,
            kind: FaultKind::Unmapped,
            width: Width::Half,
        })
    }
    fn read(&mut self, _: u32, _: Width) -> Result<u32, BusFault> {
        unreachable!()
    }
    fn write(&mut self, _: u32, _: Width, _: u32) -> Result<(), BusFault> {
        unreachable!()
    }
}
fn cpu() -> Processor {
    let mut cpu = Processor::new(START);
    cpu.regs.ivpr = IVPR;
    cpu.regs.dear = 0x13579;
    cpu.regs.mcsr = 0xabc;
    cpu.regs.msr =
        Registers::EXTERNAL_ENABLE | Registers::MACHINE_CHECK_ENABLE | Registers::PROBLEM_STATE | 2;
    cpu
}
fn issue(cpu: &mut Processor, word: u32) -> Option<e200::ExceptionEntry> {
    let mut code = Code::at(cpu, word);
    cpu.step_event(&mut code).unwrap()
}
#[test]
fn system_call_enters_ivor8_and_rfi_resumes_at_the_following_instruction() {
    let mut c = cpu();
    let old = c.regs.msr;
    let mut pipeline = Pipeline::default();
    let mut cache = DecodeCache::default();
    let mut code = Code::at(&c, 2);
    let event = c
        .step_timed(&mut code, &mut cache, &mut pipeline)
        .unwrap()
        .unwrap();
    assert_eq!(
        (event.kind, event.pc, event.vector),
        (Exception::SystemCall, START, IVPR + 0x80)
    );
    assert_eq!(event.fault, None);
    assert!(event.completed());
    assert_eq!((c.regs.srr0, c.regs.srr1), (START + 2, old));
    assert_eq!(c.regs.esr, 0x20);
    assert_eq!(c.regs.msr, 0x1002);
    assert_eq!((c.regs.dear, c.regs.mcsr), (0x13579, 0xabc));
    assert_eq!((c.retired, pipeline.last.cycles), (1, 3));
    assert!(issue(&mut c, 8).is_none());
    assert_eq!((c.regs.pc, c.regs.msr, c.retired), (START + 2, old, 2));
}
#[test]
fn se_illegal_saves_its_own_address_and_only_the_program_syndrome() {
    let mut c = cpu();
    let old = c.regs.msr;
    let e = issue(&mut c, 0).unwrap();
    assert_eq!(
        (e.kind, e.fault, e.vector),
        (Exception::IllegalInstruction, None, IVPR + 0x60)
    );
    assert_eq!((c.regs.srr0, c.regs.srr1), (START, old));
    assert_eq!((c.retired, c.regs.esr), (0, 0x08000020));
    assert_eq!((c.regs.dear, c.regs.mcsr), (0x13579, 0xabc));
    assert!(!e.completed())
}
#[test]
fn privileged_operations_observe_pr_before_their_side_effects() {
    for word in [8, 9, 0x7c808146, 0x7c800124, 0x7c8000a6, 0x7c9a02a6] {
        let mut c = cpu();
        c.regs.gpr[4] = 0xaabbccdd;
        let e = issue(&mut c, word).unwrap();
        assert_eq!(e.kind, Exception::PrivilegedInstruction);
        assert_eq!(e.fault, None);
        assert_eq!((c.regs.pc, c.retired), (IVPR + 0x60, 0));
        assert_eq!(c.regs.srr0, START);
        assert_eq!(c.regs.esr, 0x04000020);
        assert_eq!(c.regs.gpr[4], 0xaabbccdd);
        assert_eq!(c.regs.msr & Registers::PROBLEM_STATE, 0)
    }
    let mut c = cpu();
    c.regs.lr = 0xa5;
    assert!(issue(&mut c, 0x84).is_none()); // se_mflr r4
    assert_eq!(c.regs.gpr[4], 0xa5)
}
#[test]
fn trap_word_distinguishes_signed_unsigned_equal_and_unselected_conditions() {
    for (left, right, flags) in [
        (u32::MAX, 1, 17),
        (1, u32::MAX, 10),
        (7, 7, 4),
        (2, 8, 18),
        (8, 2, 9),
    ] {
        for options in 0..32 {
            let mut c = cpu();
            c.regs.gpr[4] = left;
            c.regs.gpr[5] = right;
            let tw = 0x7c000008 | options << 21 | 4 << 16 | 5 << 11;
            let event = issue(&mut c, tw);
            if options & flags == 0 {
                assert_eq!((event, c.regs.pc, c.retired), (None, START + 4, 1));
            } else {
                assert_eq!(event.unwrap().kind, Exception::Trap);
                assert_eq!((c.regs.srr0, c.regs.esr, c.retired), (START, 0x02000020, 0))
            }
        }
    }
}
#[test]
fn synchronization_does_not_swallow_an_unsupported_instruction() {
    let mut c = cpu();
    for op in [1, 0x7c0004ac, 0x7c0006ac] {
        assert!(issue(&mut c, op).is_none())
    }
    for mo in 0..32 {
        let mut held = cpu();
        assert!(issue(&mut held, 0x7c0006ac | (mo << 21)).is_none());
        assert_eq!(held.regs.pc, START + 4);
    }
    let mut code = Code::at(&c, 0xb);
    assert_eq!(
        c.step_event(&mut code),
        Err(StepError::UnknownInstruction {
            bits: 0xb,
            bytes: 2
        })
    );
    assert_eq!((c.regs.pc, c.retired, c.regs.esr), (START + 10, 3, 0))
}
