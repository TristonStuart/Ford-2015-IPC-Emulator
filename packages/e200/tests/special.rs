//! Synthetic encodings, independent from the emulator decoder.
use e200::{Bus, BusFault, Exception, Identity, Processor, Registers, StepError, Width};
struct Word(u32);
impl Bus for Word {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        Ok(if a & 2 == 0 {
            (self.0 >> 16) as u16
        } else {
            self.0 as u16
        })
    }
    fn read(&mut self, _: u32, _: Width) -> Result<u32, BusFault> {
        unreachable!()
    }
    fn write(&mut self, _: u32, _: Width, _: u32) -> Result<(), BusFault> {
        unreachable!()
    }
}
fn op(n: u32, write: bool) -> Word {
    Word(0x7c0002a6 | (u32::from(write) << 8) | 4 << 21 | (n & 31) << 16 | (n >> 5) << 11)
}
fn write(c: &mut Processor, n: u32, v: u32) {
    c.regs.gpr[4] = v;
    assert_eq!(c.step_event(&mut op(n, true)), Ok(None));
}
fn read(c: &mut Processor, n: u32) -> u32 {
    c.regs.gpr[4] = 0xcccccccc;
    assert_eq!(c.step_event(&mut op(n, false)), Ok(None));
    c.regs.gpr[4]
}
#[test]
fn reserved_selectors_follow_the_apparent_privilege_bit_before_illegal_delivery() {
    for n in 0..1024u32 {
        if matches!(n,1|8|9|26|27|48|58|59|61|62|63|272|273|286|287|304|308..=310|312..=319|515|561|572|574|575|1008|1009|1013|1015|1023)
        {
            continue;
        }
        for user in [false, true] {
            for store in [false, true] {
                let mut c = Processor::new(0x100);
                c.regs.msr = if user { Registers::PROBLEM_STATE } else { 0 };
                c.regs.ivpr = 0x23456000;
                c.regs.gpr[4] = 0xbad5;
                let e = c.step_event(&mut op(n, store)).unwrap().unwrap();
                let kind = if n & 16 != 0 && user {
                    Exception::PrivilegedInstruction
                } else {
                    Exception::IllegalInstruction
                };
                assert_eq!(e.kind, kind, "SPR {n}, store {store}, user {user}");
                assert_eq!(
                    (e.vector, c.retired, c.regs.srr0, c.regs.gpr[4]),
                    (0x23456060, 0, 0x100, 0xbad5)
                );
            }
        }
    }
}
#[test]
fn read_only_register_writes_do_not_change_the_identity_or_retire() {
    let profile = Identity {
        core: 7,
        processor_version: Some(0x12345678),
        system_version: Some(0xabcd0567),
    };
    for (n, value) in [
        (286, 7),
        (287, 0x12345678),
        (515, 0),
        (1015, 3),
        (1023, 0xabcd0567),
    ] {
        let mut c = Processor::new(0x100);
        c.identity = profile;
        assert_eq!(read(&mut c, n), value);
        c.regs.gpr[4] = 0x8800;
        let fault = c.step_event(&mut op(n, true)).unwrap().unwrap();
        assert_eq!(fault.kind, Exception::IllegalInstruction);
        assert_eq!((c.retired, c.regs.srr0, c.identity), (1, 0x104, profile));
        c.functional_reset(0);
        c.regs.msr = Registers::PROBLEM_STATE;
        if n == 515 {
            assert_eq!(read(&mut c, 515), 0)
        }
        let fault = c.step_event(&mut op(n, true)).unwrap().unwrap();
        assert_eq!(
            fault.kind,
            if n == 515 {
                Exception::IllegalInstruction
            } else {
                Exception::PrivilegedInstruction
            }
        );
    }
}
#[test]
fn missing_versions_and_unmodeled_debug_controls_are_coverage_stops() {
    for n in [287, 1023, 304, 308, 319, 561] {
        let mut c = Processor::new(0x100);
        let gap = if matches!(n, 287 | 1023) {
            StepError::MissingIdentity(n as u16)
        } else {
            StepError::UnsupportedRegister(n as u16)
        };
        assert_eq!(c.step_event(&mut op(n, false)), Err(gap));
        assert_eq!((c.retired, c.regs.pc, c.regs.esr), (0, 0x100, 0));
        c.regs.msr = Registers::PROBLEM_STATE;
        assert_eq!(
            c.step_event(&mut op(n, false)).unwrap().unwrap().kind,
            Exception::PrivilegedInstruction
        );
    }
}
#[test]
fn warm_reset_preserves_scratch_and_save_pairs_and_clears_core_controls() {
    let mut c = Processor::new(0);
    for (n, v) in [
        (272, 1),
        (273, 2),
        (574, 3),
        (575, 4),
        (48, 5),
        (63, 0x12000),
        (1008, 0x100),
        (1009, 0xff00),
        (1013, 1),
    ] {
        write(&mut c, n, v);
        assert_eq!(read(&mut c, n), v);
    }
    write(&mut c, 1009, u32::MAX);
    assert_eq!(read(&mut c, 1009), 0xff00);
    write(&mut c, 1013, 0x200);
    assert_eq!(read(&mut c, 1013), 0);
    write(&mut c, 63, 0x12fff);
    write(&mut c, 48, 0xabcdef00);
    assert_eq!(read(&mut c, 48), 0);
    c.functional_reset(0);
    for (n, v) in [
        (272, 1),
        (273, 2),
        (574, 3),
        (575, 4),
        (48, 0),
        (63, 0x12000),
        (1008, 0),
        (1009, 0),
        (1013, 0),
    ] {
        assert_eq!(read(&mut c, n), v);
    }
}

#[test]
fn return_from_debug_uses_a_distinct_pair_only_when_the_debug_apu_is_enabled() {
    let mut c = Processor::new(0);
    c.regs.dsrr0 = 0x113;
    c.regs.dsrr1 = Registers::EXTERNAL_ENABLE;
    assert_eq!(
        c.step_event(&mut Word(10 << 16)).unwrap().unwrap().kind,
        Exception::IllegalInstruction
    );
    assert_eq!(c.retired, 0);
    write(&mut c, 1008, 0x100);
    assert_eq!(c.step_event(&mut Word(10 << 16)), Ok(None));
    assert_eq!(
        (c.regs.pc, c.regs.msr, c.retired),
        (0x112, Registers::EXTERNAL_ENABLE, 2)
    );
}
