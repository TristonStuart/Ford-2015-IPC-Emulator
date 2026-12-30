//! Exercise the physical bus using processor-issued cycles so every
//! cached decode, held transfer and reset goes through the real scheduler.
mod support;
use e200::{Access, Width};
use images::{Boot, ImageSet, PBL_SIZE, Slot};
use ipc_core::{
    Coverage,
    FlashBank::{self, Code0, Code1},
    Machine, Timing,
};
use support::{literal, program};
fn store(ops: &mut Vec<u32>, a: u32, v: u32) {
    ops.extend(literal(3, a));
    ops.extend(literal(4, v));
    ops.push(0x54830000);
}
fn command(bank: FlashBank, at: u32, words: [u32; 2]) -> Vec<u32> {
    let mut ops = Vec::new();
    let b = bank.control();
    for (a, v) in [
        (b + 4, 0xa1a11111),
        (b + 4, 0),
        (b + 12, 0xc3c33333),
        (b + 12, 0),
        (b, 16),
        (at, words[0]),
        (at + 4, words[1]),
        (b, 17),
    ] {
        store(&mut ops, a, v)
    }
    ops
}

#[test]
fn the_next_fetch_waits_and_decodes_the_newly_committed_instruction() {
    // Both words after the controller store start erased.
    let next = 8 + 8 * 5 * 4;
    let ops = command(Code0, next, literal(5, 0xc001beef));
    assert_eq!(8 + 4 * ops.len() as u32, next);
    let image = program(&ops, 8);
    for timing in [Timing::Fixed, Timing::Core, Timing::Board] {
        let mut m = Machine::new(&image, Boot::Reset, Coverage::Strict).unwrap();
        m.set_timing(timing);
        m.run(ops.len() as u64).unwrap();
        let end = m.board().peripherals().flash_due().unwrap();
        assert!(m.step().unwrap().held_read);
        let tick = m.cycles();
        assert_eq!(m.run_to_event(3, end - 1).unwrap().0, 0);
        assert_eq!((m.retired(), m.regs().pc), (ops.len() as u64, next));
        assert_eq!(m.board().peek(next, Width::Word), Some(u32::MAX));
        assert_eq!(m.run_to_event(3, end).unwrap().0, 0);
        assert_eq!(m.bus_wait_ticks(), end - tick);
        assert!(!m.waiting_for_bus());
        m.run(2).unwrap();
        assert_eq!(m.regs().gpr[5], 0xc001beef);
        assert_eq!(m.board().peripherals().flash_activity(Code0).waits, 1);
        assert_eq!(m.board().data_flash_reads(), 0);
    }
}

#[test]
fn execution_continues_in_the_other_code_bank_until_a_load_targets_the_busy_bank() {
    let a = 0x90000;
    let mut ops = command(Code1, a, [0xaacc_1133, 7]);
    ops.extend(literal(3, a));
    ops.extend(literal(6, 0x55));
    let before = ops.len() as u64;
    ops.push(0x50a30000);
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(before).unwrap();
    assert_eq!(m.regs().gpr[6], 0x55);
    assert_eq!(m.board().peripherals().flash_activity(Code1).waits, 0);
    assert!(m.step().unwrap().held_read);
    m.run(1).unwrap();
    assert_eq!(m.regs().gpr[5], 0xaacc_1133);
    assert_eq!(m.retired(), before + 1);
    assert_eq!(m.board().peripherals().flash_activity(Code1).waits, 1);
    assert_eq!(m.board().peripherals().flash_activity(Code0).waits, 0);
}

#[test]
fn fetch_error_uses_the_instruction_path_and_reset_aborts_the_operation() {
    let mut ops = Vec::new();
    store(&mut ops, Code0.control() + 0x1c, 0);
    ops.extend(command(Code0, 0x2000, [0x1234, 0x5678]));
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(ops.len() as u64).unwrap();
    let pc = m.regs().pc;
    assert_eq!(
        m.step().unwrap().reset,
        Some(ipc_core::ResetCause::Checkstop)
    );
    let fault = m.last_checkstop().unwrap().fault;
    assert_eq!((fault.access, fault.address), (Access::Fetch, pc));
    assert_eq!(m.regs().pc, 8);
    assert_eq!(m.board().peek(0x2000, Width::Word), Some(u32::MAX));
    let stats = m.board().peripherals().flash_activity(Code0);
    assert_eq!((stats.blocked_reads, stats.interrupted), (1, 1));
    assert_eq!(m.bus_wait_ticks(), 0);
}

#[test]
fn both_entry_modes_read_committed_vectors_and_reset_during_a_pulse_keeps_the_old_one() {
    for (boot, slot, bank, start, entry, changed, first) in [
        (Boot::Reset, Slot::Pbl, Code0, 0, 0x18u32, 8, 0x005a005a),
        (
            Boot::Application,
            Slot::Application,
            Code1,
            PBL_SIZE,
            0x8200u32,
            0x8000,
            u32::MAX,
        ),
    ] {
        let vector = boot.entry_offset();
        let mut raw = vec![0xff; slot.capacity()];
        let mut put =
            |a: usize, v: u32| raw[a - start..a - start + 4].copy_from_slice(&v.to_be_bytes());
        put(vector - 4, first);
        put(vector, entry);
        put(changed as usize, 0xe8000000);
        let mut ops = command(bank, vector as u32 - 4, [first, changed]);
        let count = ops.len() as u64;
        ops.push(0xe8000000);
        for (i, v) in ops.iter().enumerate() {
            put(entry as usize + 4 * i, *v);
        }
        let mut images = ImageSet::default();
        images.put(slot, &raw).unwrap();
        let mut m = Machine::new(&images, boot, Coverage::Strict).unwrap();
        m.run(count).unwrap();
        let mut earlier = m.clone();
        earlier.functional_reset();
        assert_eq!(earlier.regs().pc, entry);
        assert_eq!(
            earlier
                .board()
                .peripherals()
                .flash_activity(bank)
                .interrupted,
            1
        );
        m.run(2048).unwrap();
        assert_eq!(m.board().peripherals().flash_activity(bank).programs, 1);
        m.functional_reset();
        assert_eq!(m.regs().pc, changed);
        m.run(10).unwrap();
        assert_eq!(m.regs().pc, changed);
        assert_eq!(images.entry(boot), Ok(entry));
        assert_eq!(images.get(slot), Some(&raw[..]));
    }
}
#[test]
fn a_data_array_load_holds_the_cpu_while_external_wires_continue() {
    use ipc_core::{Channel, Frame, Node};
    let mut ops = Vec::new();
    let controller = 0xc3f8c000;
    let data = 0x00800000;
    for (a, v) in [
        (controller + 4, 0xa1a11111),
        (controller + 4, 0),
        (controller + 12, 0xc3c33333),
        (controller + 12, 0),
        (controller, 16),
        (data, 0x1a2b3c4d),
        (data + 4, 0x12345678),
        (controller, 17),
    ] {
        ops.extend(literal(3, a));
        ops.extend(literal(4, v));
        ops.push(0x54830000);
    }
    ops.extend(literal(3, data));
    let before = ops.len() as u64;
    ops.extend([0x50a30000, 0xe8000000]);
    let mut input = program(&ops, 8);
    let mut raw = vec![0xff; images::DATA_FLASH_SIZE];
    raw[65535] = 0x12;
    input.put(Slot::DataFlash, &raw).unwrap();
    for policy in [Timing::Fixed, Timing::Core, Timing::Board] {
        let mut m = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
        m.set_timing(policy);
        m.run(before).unwrap();
        let pc = m.regs().pc;
        let at = m.cycles();
        let end = m.board().peripherals().data_flash_due().unwrap();
        assert_eq!(m.board().peek(data, Width::Word), Some(u32::MAX));
        assert_eq!(m.board().peek(data + 65535, Width::Byte), Some(0x12));
        assert!(m.step().unwrap().held_read);
        let mut reset = m.clone();
        assert_eq!(m.retired(), before);
        m.enqueue(Channel::Can1, Node::Vehicle, Frame::new(32, &[]).unwrap());
        let (n, e) = m.run_to_event(20, end - 1).unwrap();
        assert_eq!((n, m.cycles()), (0, at + 1));
        assert!(e.unwrap().traffic.is_empty());
        assert!(m.waiting_for_bus());
        assert!(m.run_to_event(20, end - 1).unwrap().1.is_none());
        assert_eq!(m.regs().pc, pc);
        assert_eq!(m.retired(), before);
        assert_eq!(m.board().data_flash_reads(), 0);
        assert_eq!(m.board().peek(data, Width::Word), Some(u32::MAX));
        assert_eq!(m.run_to_event(20, end).unwrap().0, 0);
        assert!(!m.waiting_for_bus());
        assert_eq!(m.bus_wait_ticks(), end - at);
        assert_eq!(m.board().peek(data, Width::Word), Some(0x1a2b3c4d));
        m.step().unwrap();
        assert_eq!(m.regs().gpr[5], 0x1a2b3c4d);
        assert_eq!(m.retired(), before + 1);
        assert_eq!(m.board().data_flash_reads(), 1);
        assert_eq!(m.board().peripherals().data_flash_activity().waits, 1);
        m.functional_reset();
        assert_eq!(m.board().peek(data + 4, Width::Word), Some(0x12345678));
        reset.functional_reset();
        assert!(!reset.waiting_for_bus());
        assert_eq!(reset.board().peek(data + 4, Width::Word), Some(u32::MAX));
        assert_eq!(
            reset
                .board()
                .peripherals()
                .data_flash_activity()
                .interrupted,
            1
        );
    }
    assert_eq!(input.get(Slot::DataFlash), Some(raw.as_slice()));
}

#[test]
fn a_guest_configured_quadspi_read_moves_graphics_to_ram_through_dma() {
    let q = 0xfffa_8000;
    let ram = 0x4000_0010;
    let mut code = Vec::new();
    for (a, v) in [
        (0xc3fd_c080, 8),
        (0xc3fd_c004, 0x30005af0),
        (0xc3fd_c004, 0x3000a50f),
        (q, 0x88),
        (q + 0x100, 5),
        (0xfffd_c000, 0x86000000),
    ] {
        store(&mut code, a, v)
    }
    for (i, value) in [
        0x87ff_fffc,
        0x0202_0000,
        4,
        0,
        ram,
        0x0020_0004,
        0,
        0x0020_0008,
    ]
    .into_iter()
    .enumerate()
    {
        store(&mut code, 0xfff4_5000 + i as u32 * 4, value);
    }
    store(&mut code, 0xfff4_400c, 1);
    store(&mut code, q + 0x164, 1 << 21);
    store(&mut code, q + 0x104, (127 << 16) | 3);
    let issued = code.len() as u64;
    code.push(0xe800_0000);
    let mut image = program(&code, 8);
    let mut data = vec![0xff; images::DATA_SIZE];
    for (offset, cell) in data[..256].iter_mut().enumerate() {
        *cell = (offset as u8) ^ 0x42;
    }
    image.put(Slot::Graphics, &data).unwrap();
    let mut m = Machine::new(&image, Boot::Reset, Coverage::Strict).unwrap();
    m.run(issued).unwrap();
    assert_eq!(m.board().peripherals().quadspi_activity().pending, 127);
    assert_eq!(m.board().peek(ram, Width::Word), Some(0));
    m.run(700).unwrap();
    for i in 0..127 {
        assert_eq!(m.board().peek(ram + i, Width::Byte), Some((i + 5) ^ 0x42));
    }
    assert_eq!(m.board().peek(ram + 127, Width::Byte), Some(0));
    assert_eq!(m.board().graphics_reads(), 0);
    let p = m.board().peripherals();
    assert_eq!(p.quadspi_activity().dma_drained, 32);
    assert_eq!(p.quadspi_activity().buffered, 0);
    assert_eq!(p.quadspi_activity().completed, 1);
    assert!(p.unmodeled.is_empty());
}
