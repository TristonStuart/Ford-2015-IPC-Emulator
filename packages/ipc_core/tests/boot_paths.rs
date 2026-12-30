use e200::{Access, FaultKind, Width};
use images::{Boot, ImageSet, PBL_SIZE, Slot};
use ipc_core::{Coverage, ExecutionError, Machine};

fn program(ops: &[u32], pc: u32) -> ImageSet {
    let mut pbl = vec![0xff; PBL_SIZE];
    pbl[..4].copy_from_slice(&0x005a005au32.to_be_bytes());
    pbl[4..8].copy_from_slice(&pc.to_be_bytes());
    for (off, n) in ops.iter().enumerate() {
        let start = 8 + off * 4;
        pbl[start..start + 4].copy_from_slice(&n.to_be_bytes())
    }
    let mut s = ImageSet::default();
    s.put(Slot::Pbl, &pbl).unwrap();
    s
}
fn literal(r: u32, value: u32) -> [u32; 2] {
    let encode = |n: u32| (n >> 11 & 31) << 16 | n & 2047;
    [
        0x7000e000 | (r << 21) | encode(value >> 16),
        0x7000c000 | (r << 21) | encode(value),
    ]
}

#[test]
fn bad_reset_vector_is_an_observation_and_never_selects_the_exe() {
    let s = program(&[], 0x80000001);
    let mut m = Machine::new(&s, Boot::Reset, Coverage::Strict).unwrap();
    let Err(ExecutionError::Bus(f)) = m.step() else {
        panic!("expected guest fetch to stop")
    };
    assert_eq!(
        (f.access, f.kind, f.address),
        (Access::Fetch, FaultKind::Alignment, 0x80000001)
    );
    assert_eq!(m.retired(), 0);
}
#[test]
fn looping_boot_code_and_black_lcd_continue_to_budget() {
    let mut m = Machine::new(&program(&[0xe8000000], 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(12345).unwrap();
    assert_eq!((m.retired(), m.regs().pc, m.scans()), (12345, 8, 0));
    m.run(1500).unwrap();
    assert_eq!(m.retired(), 13845);
}
#[test]
fn strict_stops_while_compatibility_counts_storage_fallback() {
    let mut words = literal(3, 0xc3fff000).to_vec();
    words.extend([0x50830000, 0xe8000000]);
    let input = program(&words, 8);
    let mut strict = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
    let Err(ExecutionError::Bus(f)) = strict.run(6) else {
        panic!("unknown register must stop")
    };
    assert_eq!(f.kind, FaultKind::UnsupportedRegister);
    assert_eq!(strict.retired(), 2);
    let mut compat = Machine::new(&input, Boot::Reset, Coverage::Compatibility).unwrap();
    compat.run(6).unwrap();
    assert_eq!(compat.board().peripherals().unmodeled[&0xc3fff000].reads, 1);
    assert_eq!(compat.retired(), 6);
}
#[test]
fn guest_requested_reset_reenters_vector_and_retains_gprs_and_standby_ram() {
    let mut ops = literal(3, 0x40000000).to_vec();
    ops.extend(literal(4, 123));
    ops.extend([0x54830000, 0x54832000]);
    ops.extend(literal(3, 0xc3fdc000));
    ops.extend(literal(4, 0x5af0));
    ops.push(0x54830004);
    ops.extend(literal(4, 0xa50f));
    ops.push(0x54830004);
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(ops.len() as u64).unwrap();
    assert_eq!(
        (m.resets(), m.regs().pc, m.regs().gpr[3]),
        (1, 8, 0xc3fdc000)
    );
    assert_eq!(m.regs().gpr[4], 0xa50f);
    assert_eq!(m.board().peek(0x40000000, Width::Word), Some(123));
    assert_eq!(m.board().peek(0x40002000, Width::Word), Some(0));
    m.run(ops.len() as u64).unwrap();
    assert_eq!(m.resets(), 2);
    assert_eq!(m.last_reset().unwrap().1, ipc_core::ResetCause::Software);
}
#[test]
fn executes_code_written_to_ram_by_guest() {
    let mut ops = literal(3, 0x40000000).to_vec();
    ops.extend(literal(4, 0x4814e800)); // load r4 with 1 then branch to self
    ops.extend([0x54830000, 0x00930004]); // store, se_mtlr r3, se_blr
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(10).unwrap();
    assert_eq!(m.regs().pc, 0x40000002);
    assert_eq!(m.regs().gpr[4], 1);
}

#[test]
fn guest_pwm_pulses_shorter_than_an_instruction_reach_the_sound_logic() {
    let mut ops = Vec::new();
    for (addr, value) in [
        (0xc3fdc080, 8), // enable group 0 in DRUN
        (0xc3fdc004, 0x30005af0),
        (0xc3fdc004, 0x3000a50f),
        (0xc3fe0388, 0x01000000), // FIRC
        (0xc3fa0220, 1),
        (0xc3fa0224, 4),
        (0xc3fa0228, 1),
        (0xc3fa022c, 0x02000058),
        (0xffe78000, 0x20000000), // select mux A, free-running
        (0xc3fa0000, 0x14000000), // start from CNT=1
    ] {
        ops.extend(literal(3, addr));
        ops.extend(literal(4, value));
        ops.push(0x54830000);
    }
    ops.push(0xe8000000);
    let image = program(&ops, 8);
    let mut m = Machine::new(&image, Boot::Reset, Coverage::Strict).unwrap();
    m.run((ops.len() - 1) as u64).unwrap();
    // The store that starts eMIOS lasts four clocks. At this point the
    // first B match has occurred. Its output will arrive one clock later.
    for i in 1..=100 {
        m.step().unwrap();
        let signal = m.board().peripherals().sound_signal(m.cycles());
        assert!(!signal.high);
        assert_eq!((signal.edges, signal.high_ticks), (2 * i, 4 * i));
    }
    assert!(m.board().peripherals().transfer_errors.is_empty());
    assert!(m.board().peripherals().unmodeled.is_empty());
}

#[test]
fn an_absent_channel_stops_before_the_faulting_store_retires() {
    let mut ops = literal(3, 0xc3fa0020).to_vec();
    ops.extend([0x54830000, 0xe8000000]);
    let input = program(&ops, 8);
    let mut m = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
    m.run(2).unwrap();
    let event = m.step().unwrap();
    assert_eq!(event.reset, Some(ipc_core::ResetCause::Checkstop));
    let stopped = m.last_checkstop().unwrap();
    assert_eq!(stopped.fault.kind, FaultKind::TransferError);
    assert_eq!((stopped.pc, m.retired(), m.resets()), (16, 2, 1));
    assert_eq!((m.regs().pc, m.checkstops()), (8, 1));
    assert_eq!(m.board().peek(0xc3fe4000, Width::Half), Some(8));
    m.run(3).unwrap();
    assert_eq!((m.resets(), m.retired(), m.checkstops()), (2, 4, 2));
    let mut compat = Machine::new(&input, Boot::Reset, Coverage::Compatibility).unwrap();
    compat.run(8).unwrap();
    assert_eq!(compat.retired(), 8);
    assert_eq!(
        compat.board().peripherals().transfer_errors[&0xc3fa0020].writes,
        1
    );
}

#[test]
fn disabled_checkstop_reset_stays_latched_without_replaying_the_store() {
    let mut ops = literal(3, 0xc3fe4000).to_vec();
    ops.extend(literal(4, 8));
    ops.push(0x5c830004);
    ops.extend(literal(3, 0xc3fa0020));
    ops.push(0x54830000);
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    assert!(matches!(m.run(8), Err(ExecutionError::Checkstop(_))));
    let fault = m.checkstop().unwrap();
    assert!(matches!(m.step(), Err(ExecutionError::Checkstop(_))));
    assert_eq!(
        m.board().peripherals().transfer_errors[&fault.address].writes,
        1
    );
    assert_eq!(m.checkstops(), 1);
    m.functional_reset();
    assert_eq!(m.checkstop(), None);
}

#[test]
fn a_partial_boot_rom_does_not_invent_the_unmapped_upper_half() {
    use images::{BOOT_ROM_SIZE, BOOT_WINDOW_BASE};
    let mut s = program(&[], BOOT_WINDOW_BASE);
    let mut rom = vec![0; BOOT_ROM_SIZE];
    rom[..2].copy_from_slice(&0x48f3u16.to_be_bytes());
    rom[BOOT_ROM_SIZE - 1] = 0x71;
    s.put(Slot::BootRom, &rom).unwrap();
    let mut machine = Machine::new(&s, Boot::Reset, Coverage::Strict).unwrap();
    machine.step().unwrap();
    assert_eq!(machine.regs().gpr[3], 15);
    assert_eq!(machine.regs().pc, BOOT_WINDOW_BASE + 2);
    assert_eq!(
        machine.board().peek(BOOT_WINDOW_BASE + 8191, Width::Byte),
        Some(0x71)
    );
    assert_eq!(
        machine.board().peek(BOOT_WINDOW_BASE + 8192, Width::Byte),
        None
    );
    assert_eq!(machine.board().peek(u32::MAX, Width::Byte), None)
}
#[test]
fn a_wrapped_halfword_uses_the_last_provided_boot_byte_and_the_first_program_byte() {
    let mut ops = literal(3, u32::MAX).to_vec();
    ops.push(0x58830000);
    let mut input = program(&ops, 8);
    for mode in [
        Coverage::Strict,
        Coverage::AssumeUnusedWrites,
        Coverage::Compatibility,
    ] {
        let mut m = Machine::new(&input, Boot::Reset, mode).unwrap();
        let Err(ExecutionError::Bus(f)) = m.run(3) else {
            panic!("expected missing boot byte")
        };
        assert_eq!(
            (f.address, f.width, f.kind),
            (u32::MAX, Width::Byte, FaultKind::MissingImage)
        );
        assert_eq!(m.regs().pc, 16);
        assert_eq!(m.retired(), 2)
    }
    let mut bytes = vec![0; images::BOOT_WINDOW_SIZE];
    *bytes.last_mut().unwrap() = 0xab;
    input.put(Slot::BootRom, &bytes).unwrap();
    let mut m = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
    m.run(3).unwrap();
    assert_eq!(m.regs().gpr[4], 0xab00);
}
#[test]
fn split_ram_stores_and_reads_match_the_observation_view() {
    for offset in 1..=3 {
        let at = 0x40000000 + offset;
        let mut ops = literal(3, at).to_vec();
        ops.extend(literal(4, 0x12345678));
        ops.extend([0x54830000, 0x50a30000]);
        let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
        m.run(6).unwrap();
        assert_eq!(m.board().peek(at, Width::Word), Some(0x12345678));
        assert_eq!(m.regs().gpr[5], 0x12345678);
    }
}
#[test]
fn boot_window_stores_are_read_only_and_unknown_fetches_are_distinct() {
    use images::BOOT_WINDOW_BASE;
    let mut ops = literal(3, BOOT_WINDOW_BASE).to_vec();
    ops.push(0x54830000);
    let mut s = program(&ops, 8);
    s.put(Slot::BootRom, &vec![0x54; images::BOOT_WINDOW_SIZE])
        .unwrap();
    let mut m = Machine::new(&s, Boot::Reset, Coverage::Strict).unwrap();
    let Err(ExecutionError::Bus(f)) = m.run(3) else {
        panic!("expected read-only boot memory")
    };
    assert_eq!(f.kind, FaultKind::ReadOnly);
    assert_eq!(
        m.board().peek(BOOT_WINDOW_BASE, Width::Word),
        Some(0x54545454)
    );
    let m = program(&[], BOOT_WINDOW_BASE);
    let mut m = Machine::new(&m, Boot::Reset, Coverage::Strict).unwrap();
    let Err(ExecutionError::Bus(f)) = m.step() else {
        panic!("expected missing boot ROM")
    };
    assert_eq!((f.kind, f.access), (FaultKind::MissingImage, Access::Fetch));
}

#[test]
fn a_data_array_load_holds_the_cpu_while_external_wires_continue() {
    use ipc_core::{Channel, Frame, Node, Timing};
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
fn dma_fetches_the_next_descriptor_from_guest_ram_using_board_reads() {
    let mut ops = Vec::new();
    let ram = 0x4000_0000;
    let tcd = 0xfff4_5000;
    let mut store = |a: u32, v: u32| {
        ops.extend(literal(3, a));
        ops.extend(literal(4, v));
        ops.push(0x54830000);
    };
    store(ram, 0x55aa0000);
    // The second descriptor is entirely populated by emulated CPU stores.
    for (base, words) in [
        (
            ram + 0x100,
            [ram + 1, 1, 1, 0, ram + 0x51, 0x10001, 0, 0x10001],
        ),
        (
            tcd,
            [ram, 1, 1, 0, ram + 0x50, 0x10001, ram + 0x100, 0x10011],
        ),
    ] {
        for (i, word) in words.into_iter().enumerate() {
            store(base + 4 * i as u32, word)
        }
    }
    ops.push(0xe8000000);
    let mut m = Machine::new(&program(&ops, 8), Boot::Reset, Coverage::Strict).unwrap();
    m.run(150).unwrap();
    assert_eq!(m.board().peek(ram + 0x50, Width::Half), Some(0x55aa));
    assert_eq!(m.board().peripherals().dma_count, 2);
    assert_eq!(m.board().peek(tcd + 30, Width::Half), Some(0x80));
    assert_eq!(m.exceptions(), 0);
    assert!(m.board().peripherals().unmodeled.is_empty());
}

#[test]
fn lighting_needs_two_free_addresses_and_never_replaces_a_fixture() {
    let input = program(&[0xe8000000], 8);
    let mut m = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
    let mut with_fixture = m.clone();
    assert!(with_fixture.attach_i2c(1, 0x61, [42; 256]));
    assert!(!with_fixture.attach_lighting());
    assert_eq!(with_fixture.board().lighting(), None);
    assert!(with_fixture.attach_i2c(1, 0x60, [2; 256]));
    assert!(m.attach_lighting());
    assert!(!m.attach_lighting());
    assert!(
        m.board()
            .lighting()
            .unwrap()
            .faces
            .iter()
            .all(|f| *f == Default::default())
    );
    assert!(m.board().peripherals().i2c_memory(1, 0x61).is_none());
}

#[test]
fn a_missing_version_is_resumable_with_a_measured_identity_and_survives_reset() {
    let read = |n: u32| 0x7c8002a6 | ((n & 31) << 16) | ((n >> 5) << 11);
    let input = program(&[read(287), read(1023), read(286)], 8);
    let mut m = Machine::new(&input, Boot::Reset, Coverage::Strict).unwrap();
    assert_eq!(
        m.step_event().unwrap_err(),
        ExecutionError::MissingIdentity(287)
    );
    assert_eq!((m.cycles(), m.retired(), m.regs().pc), (0, 0, 8));
    let id = ipc_core::Identity {
        core: 3,
        processor_version: Some(0x12340002),
        system_version: Some(0xacef3344),
    };
    m.set_identity(id);
    for _ in 0..2 {
        for v in [0x12340002, 0xacef3344, 3] {
            m.step().unwrap();
            assert_eq!(m.regs().gpr[4], v);
        }
        m.functional_reset();
        assert_eq!(m.identity(), id)
    }
}
