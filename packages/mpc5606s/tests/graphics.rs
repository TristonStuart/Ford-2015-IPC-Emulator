//! Explicit timing for mapped reads. At the initial 16 MHz source a
//! reference tick is one quarter of a serial clock period.
use e200::{FaultKind, Width::*};
use mpc5606s::{
    Coverage,
    GraphicsMaster::{self, Cpu, Dma},
    Peripherals, ResetCause,
};
const Q: u32 = 0xfffa8000;
const ACR: u32 = Q + 0x158;
const STATUS: u32 = Q + 0x15c;
const FLAGS: u32 = Q + 0x160;
const IC: u32 = Q + 0x104;
const BASE: u32 = 0x80000000;
fn setup() -> Peripherals {
    let mut m = Peripherals::from_drun(Coverage::Strict, Default::default(), 0x18);
    m.write(Q, Word, 0x88, 0).unwrap();
    m.write(ACR, Word, 0x40eb, 0).unwrap();
    m
}
fn wait(m: &mut Peripherals, master: GraphicsMaster, offset: u32, t: u64) {
    let f = m
        .request_graphics(master, BASE + offset, Word, t)
        .unwrap_err();
    assert_eq!(f.kind, FaultKind::WaitState);
    assert!(m.transfer_pending(master, f.address))
}
fn read(m: &mut Peripherals, master: GraphicsMaster, offset: u32, t: u64) {
    assert!(!m.transfer_pending(master, BASE + offset));
    m.request_graphics(master, BASE + offset, Word, t).unwrap()
}
fn flags(m: &Peripherals) -> u32 {
    m.peek(FLAGS, Word).unwrap()
}
fn status(m: &Peripherals) -> u32 {
    m.peek(STATUS, Word).unwrap()
}

#[test]
fn the_first_word_releases_a_caller_before_the_burst_finishes() {
    let mut m = setup();
    wait(&mut m, Cpu, 0x44, 0);
    assert_eq!(status(&m), 5);
    assert_eq!(m.deadline(), 112);
    m.advance(111);
    assert!(m.transfer_pending(Cpu, BASE + 0x44));
    m.advance(112);
    assert_eq!(status(&m), 0x105);
    read(&mut m, Cpu, 0x44, 112);
    assert_eq!(m.graphics_activity().pending, 60);
    assert_eq!(m.graphics_activity().cpu.ticks, 112);
    // Any byte from the first word is now local.
    m.request_graphics(Cpu, BASE + 0x47, Byte, 113).unwrap();
    wait(&mut m, Cpu, 0x48, 114);
    m.advance(144);
    read(&mut m, Cpu, 0x48, 144);
    m.advance(591);
    assert_eq!(flags(&m) & 1, 0);
    assert_eq!(m.graphics_activity().available, 60);
    m.advance(592);
    assert_eq!(status(&m), 0x900);
    assert_eq!(flags(&m) & 1, 1);
    read(&mut m, Cpu, 0x80, 592);
    let a = m.graphics_activity();
    assert_eq!((a.bursts, a.completed, a.words, a.hits), (1, 1, 16, 2));
    assert_eq!((a.cpu.reads, a.cpu.waits, a.cpu.ticks), (4, 2, 142));
    assert_eq!(m.quadspi_activity().buffered, 0);
}
#[test]
fn each_master_retains_its_response_when_a_different_address_redirects_the_burst() {
    let mut m = setup();
    wait(&mut m, Cpu, 0x10, 0);
    wait(&mut m, Dma, 0x20, 1);
    m.advance(112);
    read(&mut m, Cpu, 0x10, 112);
    assert!(m.transfer_pending(Dma, BASE + 0x20));
    wait(&mut m, Cpu, 0x200, 120);
    m.advance(240);
    assert!(!m.transfer_pending(Dma, BASE + 0x20));
    wait(&mut m, Cpu, 0x200, 240);
    assert_eq!(m.graphics_activity().replaced, 1);
    // The other master can still receive its previous completed word.
    read(&mut m, Dma, 0x20, 244);
    let mut fork = m.clone();
    m.advance(352);
    read(&mut m, Cpu, 0x200, 352);
    assert_eq!(m.graphics_activity().cpu.ticks, 344);
    assert_eq!(m.graphics_activity().dma.ticks, 243);
    assert_eq!(m.graphics_activity().bursts, 2);
    fork.reset_at(ResetCause::Host, 351);
    fork.advance(500);
    assert_eq!(fork.graphics_activity().replaced, 2);
    assert_eq!(fork.graphics_activity().pending, 0);
    assert_eq!(fork.graphics_activity().dma.reads, 1);
}
#[test]
fn an_ip_command_holds_the_aperture_and_an_active_burst_rejects_an_ip_command() {
    let mut m = setup();
    m.write(IC, Word, 0x10035, 0).unwrap();
    wait(&mut m, Dma, 0, 4);
    assert_eq!(m.deadline(), 64);
    m.advance(64);
    wait(&mut m, Dma, 0, 64);
    assert_eq!(m.deadline(), 176);
    m.write(FLAGS, Word, 1, 65).unwrap();
    m.write(IC, Word, 0x10005, 66).unwrap();
    assert_eq!(flags(&m) & 0xe1, 0x80);
    assert_eq!(m.peek(IC, Word), Some(0x10035));
    assert_eq!(m.deadline(), 176);
    m.advance(176);
    read(&mut m, Dma, 0, 176);
    assert_eq!(m.graphics_activity().dma.ticks, 172);
    assert_eq!(m.graphics_activity().dma.waits, 1);
    assert_eq!(m.quadspi_activity().completed, 1);
}
#[test]
fn clock_freeze_holds_the_incomplete_word_without_a_premature_reply() {
    let mut m = setup();
    wait(&mut m, Cpu, 24, 0);
    let policy = |m: &mut Peripherals, mask, now| {
        m.write(0xc3fdc080, Word, mask, now).unwrap();
        m.write(0xc3fdc004, Word, 0x30005af0, now).unwrap();
        m.write(0xc3fdc004, Word, 0x3000a50f, now).unwrap();
        m.advance(now + 1);
    };
    policy(&mut m, 0, 63);
    m.advance(500);
    assert!(m.transfer_pending(Cpu, BASE + 24));
    policy(&mut m, 8, 563);
    m.advance(611);
    assert!(m.transfer_pending(Cpu, BASE + 24));
    m.advance(612);
    read(&mut m, Cpu, 24, 612);
    assert_eq!(m.graphics_activity().cpu.ticks, 612);
}
#[test]
fn undefined_read_configuration_is_an_explicit_gap() {
    let mut m = setup();
    for (i, acr) in [3, 0x4403, 0x04ff].into_iter().enumerate() {
        m.write(ACR, Word, acr, i as u64).unwrap();
        let bad = m.request_graphics(Cpu, BASE, Word, i as u64).unwrap_err();
        assert_eq!(bad.kind, FaultKind::UnsupportedRegister);
        assert_eq!(m.graphics_activity().bursts, 0);
        assert_eq!(status(&m), 0);
    }
}
