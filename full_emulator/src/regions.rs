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

/// [OBSERVER BOOT-01] Evidence is scoped to this reset epoch. It does
/// not depend on a filename, a known entry point or a specific firmware.
#[derive(Clone, Default)]
pub(crate) struct BootWatch {
    entered: Option<u64>,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct BootStatus {
    pub application_executed: bool,
    pub since_reset: u64,
    pub populated: bool,
}

impl BootWatch {
    pub fn seen(&self, resets: u64) -> bool {
        self.entered == Some(resets)
    }
    pub fn enter(&mut self, resets: u64) {
        self.entered = Some(resets)
    }
    pub fn clear(&mut self) {
        self.entered = None;
    }
    pub fn status(&self, bench: &crate::Bench) -> BootStatus {
        let m = &bench.machine;
        BootStatus {
            application_executed: self.seen(m.resets()),
            since_reset: m
                .cycles()
                .saturating_sub(m.last_reset().map_or(0, |(tick, _)| tick)),
            populated: bench
                .display
                .as_ref()
                .is_some_and(display::Framebuffer::populated),
        }
    }
}
