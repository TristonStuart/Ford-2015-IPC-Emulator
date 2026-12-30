//! Standalone input report shared with the Mac profile editor. Reads
//! normalized slots before the first execution slot. Keep paths and
//! personal configuration out of the protocol.
use full_emulator::Bench;
use images::{Boot, Encoding, ImageSet, Slot};

pub fn report(images: &ImageSet, bench: &Bench, formats: &[&str; 6], mode: Boot, real: bool) {
    println!("Boot    {:?}    0x{:08x}", mode, bench.machine.regs().pc);
    println!("Slot    Source    Bytes    CRC32");
    for slot in [
        Slot::Pbl,
        Slot::Application,
        Slot::Graphics,
        Slot::Eeprom(Encoding::Physical),
        Slot::DataFlash,
        Slot::BootRom,
    ] {
        let label = crate::load::label(slot);
        let (kind, len, checksum) = match images.get(slot) {
            Some(data) => (
                if real {
                    formats[slot.index()]
                } else {
                    "Synthetic"
                },
                data.len(),
                format!("{:08x}", images::crc32(data)),
            ),
            None => (
                if slot == Slot::BootRom {
                    "Unknown"
                } else {
                    "Erased"
                },
                0,
                "-".to_string(),
            ),
        };
        println!("{label:<8}{kind:<12}{len:>8}    {checksum}");
    }
    for bus in ipc_core::Channel::ALL {
        let stats = bench.machine.board().peripherals().can_stats(bus);
        println!(
            "CAN{}    {} bit/s    {} recorded frames",
            bus as u8, stats.wire_rate, stats.logged
        )
    }
    let entry = bench.machine.regs().pc;
    if entry & 1 != 0 {
        println!("Note    Unaligned entry word. The original value is preserved.")
    } else if entry < images::PROGRAM_SIZE as u32
        && images
            .get(if entry < images::PBL_SIZE as u32 {
                Slot::Pbl
            } else {
                Slot::Application
            })
            .is_none()
    {
        println!("Note    Entry points into an absent code image. That range starts erased.");
    } else if bench
        .machine
        .board()
        .peek(entry, ipc_core::Width::Half)
        .is_none()
    {
        println!("Note    Entry has no mapped bytes in this profile.")
    }
    println!("PASS input check only. No guest instructions executed.");
}
