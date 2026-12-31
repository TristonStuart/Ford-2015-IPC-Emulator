//! Redistributable VLE program to test CPU -> MMIO -> display scanout.
use images::{DATA_SIZE, ImageSet, PBL_SIZE, Slot};

/// [MODEL SAMPLE-01] Optional, fixed GT bench input in logical polarity.
/// The caller must select it. The machine only sees an ordinary chip image.
pub const GT_EEPROM: &[u8; images::CHIP_SIZE] =
    include_bytes!("../../example_assets/2015_mustang_gt/synthetic-gt-logical.bin");

fn constant(program: &mut Vec<u32>, reg: u32, value: u32) {
    let split = |v: u32| ((v >> 11 & 31) << 16) | (v & 2047);
    program.push(0x7000e000 | (reg << 21) | split(value >> 16)); // e_lis
    program.push(0x7000c000 | (reg << 21) | split(value)); // e_or2i
}

pub fn pattern() -> ImageSet {
    let mut program = vec![0x005a005a, 8];
    // Select the reset oscillator on AC0 and divide it by two. The
    // controller's reset porch and sync values give 489 x 281 clocks.
    constant(&mut program, 3, 0xc3fe0000);
    constant(&mut program, 4, 0x01000000);
    program.push(0x54830380); // e_stw r4,CGM_AC0_SC(r3)
    // The clock policy takes effect only on a requested transition.
    // Enable group 0 in DRUN and re-enter DRUN on the reset oscillator.
    constant(&mut program, 3, 0xc3fdc000);
    for (offset, value) in [(0x80, 8), (4, 0x30005af0), (4, 0x3000a50f)] {
        constant(&mut program, 4, value);
        program.push(0x54830000 | offset);
    }
    constant(&mut program, 3, 0xffe7c000);
    for (offset, value) in [
        (0x214, 1),
        (0x1d8, 272 << 16 | 30),
        (0, 272 << 16 | 480),
        (8, 0x80000000),
        (12, 0x80040000),
        (0x1d0, 0x4001),
    ] {
        constant(&mut program, 4, value);
        program.push(0x54830000 | offset); // e_stw r4,offset(r3)
    }
    program.push(0xe8000000); // se_b .
    let mut pbl: Vec<u8> = program.into_iter().flat_map(u32::to_be_bytes).collect();
    pbl.resize(PBL_SIZE, 0xff);
    let mut data = vec![0xff; DATA_SIZE];
    let colors = [
        0xf7beu16, 0xfec0, 0x07df, 0x066b, 0xc13f, 0xe9e8, 0x1a59, 0x1082,
    ];
    for y in 0..272 {
        for x in 0..480 {
            let v = (x * 32 / 480) as u16;
            let pixel = if y < 190 {
                colors[x / 60]
            } else if y < 204 {
                0
            } else {
                (v << 11) | (v << 6) | v
            };
            let at = (y * 480 + x) * 2;
            data[at..at + 2].copy_from_slice(&pixel.to_be_bytes());
        }
    }
    let mut images = ImageSet::default();
    images.put(Slot::Pbl, &pbl).unwrap();
    images.put(Slot::Graphics, &data).unwrap();
    images
}

/// A tiny ROM for verifying wake behavior without a vehicle image. Store
/// one word on each side of the SRAM retention boundary, arm PB10, enter
/// STANDBY. Reaching the final self-branch means the transition was denied.
pub fn standby() -> ImageSet {
    let mut code = vec![0x005a005a, 8];
    for (address, value) in [
        (0x40000000, 0x10203040),
        (0x40002000, 0x11223344),
        (0xc3f94014, 0x20), // clear a previous wake
        (0xc3f9402c, 0x20), // WKUP5 falling edge
        (0xc3f9401c, 0x20), // wake with interrupts still masked
        (0xc3fdc008, 0x201f),
        (0xc3fdc054, 0x0085000f),
        (0xc3fdc004, 0xd0005af0),
        (0xc3fdc004, 0xd000a50f),
    ] {
        constant(&mut code, 3, address);
        constant(&mut code, 4, value);
        code.push(0x54830000); // e_stw r4,0(r3)
    }
    code.push(0xe8000000);
    let mut pbl: Vec<_> = code.into_iter().flat_map(u32::to_be_bytes).collect();
    pbl.resize(PBL_SIZE, 0xff);
    let mut images = ImageSet::default();
    images.put(Slot::Pbl, &pbl).unwrap();
    images
}
