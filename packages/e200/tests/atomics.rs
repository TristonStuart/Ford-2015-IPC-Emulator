//! e200z0RM 3.4. The external responder can reject a conditional
//! store independently of the processor's own one-bit reservation.
use e200::{
    Access, Bus, BusFault, DecodeCache, Exception, FaultKind, Processor, Registers, Width,
    timing::Pipeline,
};

const LOAD: u32 = 0x7c83_2828; // lwarx r4,r3,r5
const STORE: u32 = 0x7c83_292d; // stwcx. r4,r3,r5

#[derive(Default)]
struct Memory {
    op: u32,
    events: Vec<(Access, u32, u32)>,
    reject: bool,
    fault: bool,
}
impl Bus for Memory {
    fn fetch16(&mut self, addr: u32) -> Result<u16, BusFault> {
        Ok(if addr & 2 == 0 {
            (self.op >> 16) as u16
        } else {
            self.op as u16
        })
    }
    fn read(&mut self, addr: u32, width: Width) -> Result<u32, BusFault> {
        assert_eq!(width, Width::Word);
        self.events.push((Access::Read, addr, 0));
        if self.fault {
            return Err(BusFault {
                address: addr,
                width,
                access: Access::Read,
                kind: FaultKind::TransferError,
            });
        }
        Ok(0x12345678)
    }
    fn write(&mut self, addr: u32, width: Width, data: u32) -> Result<(), BusFault> {
        self.events.push((Access::Write, addr, data));
        if self.fault {
            return Err(BusFault {
                address: addr,
                width,
                access: Access::Write,
                kind: FaultKind::TransferError,
            });
        }
        Ok(())
    }
    fn store_conditional(&mut self, addr: u32, data: u32) -> Result<bool, BusFault> {
        if self.reject {
            return Ok(false);
        }
        self.write(addr, Width::Word, data)?;
        Ok(true)
    }
}
fn pair() -> (Processor, Memory) {
    let mut c = Processor::new(0);
    c.regs.gpr[3] = 0x100;
    c.regs.gpr[5] = 8;
    c.regs.cr = 0xf1248124;
    c.regs.xer = Registers::SUMMARY_OVERFLOW;
    let b = Memory {
        op: LOAD,
        ..Default::default()
    };
    (c, b)
}
#[test]
fn no_address_comparison_on_the_core_and_a_clear_after_one_store() {
    let (mut c, mut b) = pair();
    c.step(&mut b).unwrap();
    assert_eq!(c.regs.hid1, 0x80);
    assert_eq!(c.regs.gpr[4], 0x12345678);
    c.regs.gpr[5] = 0x1c;
    b.op = STORE;
    c.step(&mut b).unwrap();
    assert_eq!(c.regs.cr, 0x31248124);
    assert_eq!(c.regs.hid1, 0);
    c.regs.gpr[5] = 3;
    // With no reservation, even an unaligned address has no access.
    c.step(&mut b).unwrap();
    assert_eq!(c.regs.cr, 0x11248124);
    assert_eq!(
        b.events,
        [(Access::Read, 0x108, 0), (Access::Write, 0x11c, 0x12345678)]
    );
    assert_eq!(c.retired, 3);
}
#[test]
fn external_loss_and_controller_rejection_both_report_failure() {
    for external in [false, true] {
        let (mut c, mut b) = pair();
        c.step(&mut b).unwrap();
        if external {
            c.clear_reservation()
        } else {
            b.reject = true
        }
        b.op = STORE;
        c.step(&mut b).unwrap();
        assert_eq!(c.regs.cr, 0x11248124);
        assert_eq!(c.regs.hid1, 0);
        assert_eq!(b.events.len(), 1);
    }
}
#[test]
fn alignment_precedes_the_access_and_a_fault_does_not_consume_the_reservation() {
    for load in [true, false] {
        for address_fault in [true, false] {
            let (mut c, mut b) = pair();
            if !load {
                c.step(&mut b).unwrap();
                b.op = STORE;
            }
            c.regs.msr = Registers::EXTERNAL_ENABLE;
            c.regs.gpr[5] = if address_fault { 7 } else { 8 };
            b.fault = !address_fault;
            let before = b.events.len();
            let pc = c.regs.pc;
            let evt = c.step_event(&mut b).unwrap().unwrap();
            assert_eq!(
                evt.kind,
                if address_fault {
                    Exception::Alignment
                } else {
                    Exception::DataStorage
                }
            );
            assert_eq!(b.events.len(), before + usize::from(!address_fault));
            assert_eq!(c.regs.srr0, pc);
            assert_eq!(c.regs.hid1 & 0x80, if load { 0 } else { 0x80 });
            assert_eq!(c.regs.cr, 0xf1248124);
            assert_eq!(c.retired, u64::from(!load));
        }
    }
}
#[test]
fn external_interrupt_clears_only_when_icr_is_set() {
    for icr in [0, 0x20000] {
        let (mut c, mut b) = pair();
        c.regs.hid0 = icr;
        c.step(&mut b).unwrap();
        c.software_vectored_interrupt();
        assert_eq!(c.regs.hid1, if icr == 0 { 0x80 } else { 0 });
        c.functional_reset(0);
        assert_eq!(c.regs.hid1, 0);
    }
}
#[test]
fn a_failed_condition_never_charges_a_phantom_data_access() {
    let (mut c, mut b) = pair();
    let mut cache = DecodeCache::default();
    let mut pipeline = Pipeline::default();
    for (op, data) in [
        (STORE, None),
        (LOAD, Some(false)),
        (STORE, Some(true)),
        (STORE, None),
    ] {
        b.op = op;
        c.step_timed(&mut b, &mut cache, &mut pipeline).unwrap();
        assert_eq!(pipeline.last.data.map(|d| d.store), data);
        assert_eq!(pipeline.last.cycles, 1);
    }
}
