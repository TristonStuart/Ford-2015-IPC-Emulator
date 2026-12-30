//! Execution cost policy. Host pacing never changes these counts.
use e200::timing::{Cost, Pipeline};
use mpc5606s::{Peripherals, ReadBuffers};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Timing {
    #[default]
    Fixed,
    Core,
    Board,
}
impl Timing {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Core => "core",
            Self::Board => "board",
        }
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CycleCounts {
    pub issue: u64,
    pub dependencies: u64,
    pub splits: u64,
    pub flash_hits: u64,
    pub flash_misses: u64,
    pub flash_wait: u64,
    pub bridge_wait: u64,
}
impl CycleCounts {
    pub fn total(&self) -> u64 {
        self.issue + self.flash_wait + self.bridge_wait
    }
}

#[derive(Default, Clone)]
pub(crate) struct Estimate {
    pub policy: Timing,
    pub pipeline: Pipeline,
    pub counts: CycleCounts,
    pub buffers: ReadBuffers,
}
impl Estimate {
    pub fn new(policy: Timing) -> Self {
        Self {
            policy,
            ..Default::default()
        }
    }
    pub fn reset(&mut self) {
        self.pipeline = Pipeline::default();
        self.buffers = ReadBuffers::default();
    }
    #[inline]
    fn flash_read(&mut self, a: u32, instruction: bool) -> u32 {
        let Some((hit, wait)) = self.buffers.access(a, instruction) else {
            return 0;
        };
        if hit {
            self.counts.flash_hits += 1
        } else {
            self.counts.flash_misses += 1
        }
        self.counts.flash_wait += u64::from(wait);
        wait
    }
    // [ASSUMPTION CLOCK-06] Count every touched aligned bus word,
    // without overlap between the instruction, data and peripheral ports.
    // The PBRIDGE permits two-clock reads and three-clock writes.
    // Charge only the cycles beyond the single core access already paid.
    #[inline]
    fn board_waits(&mut self, cost: Cost, config: [u32; 2]) -> u32 {
        self.buffers.configure(config);
        let mut waits = 0;
        if cost.length > 0 {
            waits += self.flash_read(cost.pc, true);
            if cost.length == 4 && cost.pc & 2 != 0 {
                waits += self.flash_read(cost.pc.wrapping_add(2), true)
            }
        }
        if let Some(data) = cost.data {
            let beats = ((data.address & 3) + data.bytes).div_ceil(4);
            for beat in 0..beats {
                let addr = (data.address & !3).wrapping_add(beat * 4);
                if data.store
                    && let Some(bank) = mpc5606s::FlashBank::for_address(addr)
                {
                    let port = usize::from(bank == mpc5606s::FlashBank::Data);
                    let delay = config[port] >> 22 & 31;
                    self.counts.flash_wait += u64::from(delay);
                    waits += delay;
                } else if Peripherals::mapped(addr) && addr < images::BOOT_WINDOW_BASE {
                    let delay = if data.store { 2 } else { 1 };
                    self.counts.bridge_wait += u64::from(delay);
                    waits += delay;
                } else if !data.store {
                    waits += self.flash_read(addr, false)
                }
            }
        }
        waits
    }
    #[inline]
    pub fn charge<const WAITS: bool>(&mut self, config: [u32; 2]) -> u32 {
        let cost = self.pipeline.last;
        self.counts.issue += u64::from(cost.cycles);
        self.counts.dependencies += u64::from(cost.address_stall);
        self.counts.splits += u64::from(cost.split);
        let waits = if WAITS {
            self.board_waits(cost, config)
        } else {
            0
        };
        cost.cycles + waits
    }
}
