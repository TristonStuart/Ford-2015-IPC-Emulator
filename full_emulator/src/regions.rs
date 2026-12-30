//! [OBSERVER REGION-01] Address ranges label attempted fetches. Being
//! in flash or RAM says nothing about which guest routine is present,
//! whether an image is accepted, or whether a transfer succeeded.
pub const NAMES: [&str; 5] = ["PBL", "Application", "SRAM", "Other", "BootWindow"];
pub type Profile = debugger::Regions<5>;

pub fn index(pc: u32) -> usize {
    if pc < images::PBL_SIZE as u32 {
        0
    } else if pc < images::PROGRAM_SIZE as u32 {
        1
    } else if (0x40000000..0x4000c000).contains(&pc) {
        2
    } else if pc >= images::BOOT_WINDOW_BASE {
        4
    } else {
        3
    }
}
pub fn label(pc: u32) -> &'static str {
    NAMES[index(pc)]
}
