//! Hold a selected bus request for two attempts and record every beat.
use e200::{
    Access::{self, *},
    Bus, BusFault, DecodeCache, FaultKind, Processor, StepError,
    Width::{self, *},
    timing::Pipeline,
};

struct Link {
    instruction: u32,
    waiting: u32,
    remaining: u8,
    calls: Vec<(Access, u32, Width)>,
    writes: Vec<(u32, u32)>,
}
impl Link {
    fn new(instruction: u32, waiting: u32) -> Self {
        Self {
            instruction,
            waiting,
            remaining: 2,
            calls: Vec::new(),
            writes: Vec::new(),
        }
    }
    fn cycle(&mut self, access: Access, address: u32, width: Width) -> Result<(), BusFault> {
        self.calls.push((access, address, width));
        if address == self.waiting && self.remaining != 0 {
            self.remaining -= 1;
            return Err(BusFault {
                address,
                width,
                access,
                kind: FaultKind::WaitState,
            });
        }
        Ok(())
    }
}
impl Bus for Link {
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        self.cycle(Fetch, a, Half)?;
        Ok(if a == 0 {
            (self.instruction >> 16) as u16
        } else {
            self.instruction as u16
        })
    }
    fn read(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        self.cycle(Read, a, w)?;
        Ok((0..w as u32).fold(0, |v, n| (v << 8) | ((a + n) & 255)))
    }
    fn write(&mut self, a: u32, w: Width, v: u32) -> Result<(), BusFault> {
        self.cycle(Write, a, w)?;
        self.writes.push((a, v));
        Ok(())
    }
}
fn held(result: Result<(), StepError>) {
    assert!(matches!(result,Err(StepError::Bus(f)) if f.kind==FaultKind::WaitState))
}

#[test]
fn waiting_for_the_second_halfword_retains_the_first_one_and_clones_independently() {
    let mut b = Link::new(0x50830000, 2);
    let mut cpu = Processor::new(0);
    cpu.regs.gpr[3] = 0x100;
    held(cpu.step(&mut b));
    let mut reset = cpu.clone();
    // Change the first halfword while waiting. The latched prefix is
    // a load even though a fresh fetch would now decode a store.
    b.instruction = 0x54830000;
    held(cpu.step(&mut b));
    assert_eq!((cpu.regs.pc, cpu.retired), (0, 0));
    cpu.step(&mut b).unwrap();
    assert_eq!(cpu.regs.gpr[4], 0x00010203);
    assert_eq!(
        b.calls,
        [
            (Fetch, 0, Half),
            (Fetch, 2, Half),
            (Fetch, 2, Half),
            (Fetch, 2, Half),
            (Read, 0x100, Word)
        ]
    );
    reset.functional_reset(0);
    reset.step(&mut b).unwrap();
    assert_eq!(b.writes, [(0x100, 0)]);
}

#[test]
fn completed_lanes_are_not_replayed_on_split_reads_or_writes() {
    for (op, access) in [(0x50830000, Read), (0x54830000, Write)] {
        let mut b = Link::new(op, 0x104);
        let mut cpu = Processor::new(0);
        cpu.regs.gpr[3] = 0x101;
        cpu.regs.gpr[4] = 0x12345678;
        for _ in 0..2 {
            held(cpu.step(&mut b));
            assert_eq!(cpu.regs.gpr[4], 0x12345678);
            assert_eq!(cpu.retired, 0);
        }
        cpu.step(&mut b).unwrap();
        assert_eq!(
            b.calls,
            [
                (Fetch, 0, Half),
                (Fetch, 2, Half),
                (access, 0x101, Three),
                (access, 0x104, Byte),
                (access, 0x104, Byte),
                (access, 0x104, Byte)
            ]
        );
        if access == Read {
            assert_eq!(cpu.regs.gpr[4], 0x01020304)
        } else {
            assert_eq!(b.writes, [(0x101, 0x123456), (0x104, 0x78)])
        }
        assert_eq!((cpu.regs.pc, cpu.retired), (4, 1));
    }
}

#[test]
fn multiple_load_retains_effective_address_and_cost_when_the_base_is_overwritten() {
    let op = 0x18000000 | 28 << 21 | 28 << 16 | 8 << 8;
    let mut cpu = Processor::new(0);
    cpu.regs.gpr[28] = 0x100;
    let mut reference = cpu.clone();
    let mut timing = Pipeline::default();
    let mut cache = DecodeCache::default();
    let mut b = Link::new(op, 0x108);
    for _ in 0..2 {
        held(cpu.step_timed(&mut b, &mut cache, &mut timing).map(|_| ()));
        assert_eq!(cpu.retired, 0);
        assert_eq!(&cpu.regs.gpr[28..], [0x00010203, 0x04050607, 0, 0]);
    }
    cpu.step_timed(&mut b, &mut cache, &mut timing).unwrap();
    let mut other = Pipeline::default();
    reference
        .step_timed(&mut Link::new(op, 0x200), &mut cache, &mut other)
        .unwrap();
    assert_eq!(timing, other);
    assert_eq!(cpu, reference);
    assert_eq!(
        &b.calls[2..],
        [
            (Read, 0x100, Word),
            (Read, 0x104, Word),
            (Read, 0x108, Word),
            (Read, 0x108, Word),
            (Read, 0x108, Word),
            (Read, 0x10c, Word)
        ]
    );
}

#[test]
fn repeated_waits_on_different_registers_resume_in_order() {
    let mut cpu = Processor::new(0);
    cpu.regs.gpr[3] = 0x200;
    cpu.regs.gpr[28..].copy_from_slice(&[11, 22, 33, 44]);
    let mut b = Link::new(0x18000000 | 28 << 21 | 3 << 16 | 9 << 8, 0x204);
    held(cpu.step(&mut b));
    b.waiting = 0x20c;
    held(cpu.step(&mut b));
    assert_eq!(b.writes, [(0x200, 11), (0x204, 22), (0x208, 33)]);
    cpu.step(&mut b).unwrap();
    assert_eq!(
        b.writes,
        [(0x200, 11), (0x204, 22), (0x208, 33), (0x20c, 44)]
    );
    assert_eq!(cpu.retired, 1);
}

#[test]
fn held_prefix_and_faulted_fetch_costs_do_not_reuse_an_earlier_data_access() {
    let mut p = Processor::new(0);
    let mut timing = Pipeline::default();
    let mut cache = DecodeCache::default();
    let mut b = Link::new(0x50830000, 2);
    p.regs.gpr[3] = 0x104;
    timing.last.length = 4;
    timing.last.data = Some(e200::timing::DataAccess {
        address: 0x120,
        bytes: 4,
        store: false,
    });
    held(p.step_timed(&mut b, &mut cache, &mut timing).map(|_| ()));
    assert_eq!(
        timing.last,
        e200::timing::Cost {
            pc: 0,
            cycles: 1,
            ..Default::default()
        }
    );
    p.external_interrupt(100);
    assert_eq!(p.regs.pc, 0);
    held(p.step_timed(&mut b, &mut cache, &mut timing).map(|_| ()));
    p.step_timed(&mut b, &mut cache, &mut timing).unwrap();
    assert_eq!(timing.last.data.unwrap().address, 0x104);
    assert_eq!(p.regs.gpr[4], 0x04050607);
    p.external_interrupt(100);
    assert_ne!(p.regs.pc, 4);
}
#[test]
fn reset_during_a_split_operand_discards_the_latched_high_bytes() {
    let mut p = Processor::new(0);
    let mut b = Link::new(0x50830000, 0x104);
    p.regs.gpr[3] = 0x101;
    held(p.step(&mut b));
    p.functional_reset(0);
    p.regs.gpr[3] = 0x115;
    p.step(&mut b).unwrap();
    assert_eq!(p.regs.gpr[4], 0x15161718);
    assert_eq!(p.retired, 1);
}
