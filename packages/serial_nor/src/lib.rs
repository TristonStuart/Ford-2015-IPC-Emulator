//! Standalone 24-bit serial NOR user array. The caller owns the bus
//! clock and supplies the tick of each completed command. No CPU,
//! register, firmware parser, transport or file dependencies.
use std::sync::{Arc, OnceLock};

pub const SIZE: usize = 1 << 24;
pub const PAGE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erase {
    Sector,
    Block32,
    Block64,
    Chip,
}
impl Erase {
    pub fn size(self) -> usize {
        match self {
            Self::Sector => 4096,
            Self::Block32 => 32768,
            Self::Block64 => 65536,
            Self::Chip => SIZE,
        }
    }
}
/// Durations in caller ticks. A different chip can supply its own values.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub page: u64,
    pub sector: u64,
    pub block32: u64,
    pub block64: u64,
    pub chip: u64,
}
impl Timing {
    /// [ASSUMPTION NOR-01] Nominal W25Q128FV comparison. The actual
    /// package and its timings have not been measured on the FR33 board.
    pub fn nominal(hz: u64) -> Self {
        let ticks = |us: u64| {
            (u128::from(us) * u128::from(hz))
                .div_ceil(1_000_000)
                .min(u128::from(u64::MAX)) as u64
        };
        Self {
            page: ticks(700),
            sector: ticks(45_000),
            block32: ticks(120_000),
            block64: ticks(150_000),
            chip: ticks(40_000_000),
        }
    }
    fn duration(self, kind: Erase) -> u64 {
        match kind {
            Erase::Sector => self.sector,
            Erase::Block32 => self.block32,
            Erase::Block64 => self.block64,
            Erase::Chip => self.chip,
        }
    }
}

/// A page latch wraps within one 256-byte page. A long command replaces
/// earlier lanes before the final chip-select edge. Unwritten ones leave
/// existing cells unchanged when the program pulse eventually completes.
#[derive(Clone)]
pub struct Page {
    start: usize,
    cursor: u8,
    lanes: Box<[u8; PAGE]>,
    empty: bool,
}
impl Page {
    pub fn new(address: u32) -> Self {
        Self {
            start: address as usize & (SIZE - PAGE),
            cursor: address as u8,
            lanes: Box::new([0xff; PAGE]),
            empty: true,
        }
    }
    pub fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.empty = false;
            self.lanes[self.cursor as usize] = byte;
            self.cursor = self.cursor.wrapping_add(1);
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub programs: u64,
    pub erases: u64,
    pub ignored: u64,
    pub changed_bytes: u64,
    pub last_change: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Program,
    Erase(Erase),
}
impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Program => "Program",
            Self::Erase(Erase::Sector) => "Erase4K",
            Self::Erase(Erase::Block32) => "Erase32K",
            Self::Erase(Erase::Block64) => "Erase64K",
            Self::Erase(Erase::Chip) => "EraseAll",
        }
    }
}
#[derive(Clone)]
enum Operation {
    Program(Page),
    Erase { start: usize, kind: Erase },
}
#[derive(Clone)]
pub struct Device {
    bytes: Arc<[u8]>,
    enabled: bool,
    timing: Timing,
    pending: Option<(u64, Operation)>,
    events: Activity,
}
impl Device {
    pub fn blank(timing: Timing) -> Self {
        static ERASED: OnceLock<Arc<[u8]>> = OnceLock::new();
        Self {
            bytes: ERASED.get_or_init(|| vec![0xff; SIZE].into()).clone(),
            timing,
            enabled: false,
            pending: None,
            events: Activity::default(),
        }
    }
    /// Attach user cells while idle. Short fixtures have an erased
    /// tail. There is no implicit write-back to the source.
    pub fn attach(&mut self, bytes: Arc<[u8]>) -> bool {
        if self.pending.is_some() || bytes.len() > SIZE {
            return false;
        }
        self.bytes = if bytes.len() == SIZE {
            bytes
        } else {
            let mut padded = vec![0xff; SIZE];
            padded[..bytes.len()].copy_from_slice(&bytes);
            padded.into()
        };
        true
    }
    pub fn committed(&self) -> &[u8] {
        &self.bytes
    }
    pub fn activity(&self) -> Activity {
        self.events
    }
    pub fn deadline(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.0)
    }
    pub fn phase(&self) -> Phase {
        match self.pending.as_ref().map(|p| &p.1) {
            None => Phase::Idle,
            Some(Operation::Program(_)) => Phase::Program,
            Some(Operation::Erase { kind, .. }) => Phase::Erase(*kind),
        }
    }
    pub fn status(&self) -> u8 {
        u8::from(self.pending.is_some()) | (u8::from(self.enabled) << 1)
    }
    /// Count a command sampled while busy even if the prior pulse
    /// finishes before this later chip-select edge.
    pub fn count_ignored(&mut self) {
        self.events.ignored += 1
    }
    pub fn write_enable(&mut self, enabled: bool) -> bool {
        if self.pending.is_some() {
            self.events.ignored += 1;
            return false;
        }
        self.enabled = enabled;
        true
    }
    /// [MODEL NOR-02] Ordinary user cells, WEL and BUSY only. No
    /// personalized status bits or nonvolatile protection map is
    /// supplied with the user image. Status changes are unsupported.
    fn begin(&mut self, now: u64, duration: u64, op: Operation) -> bool {
        if !self.enabled || self.pending.is_some() {
            self.events.ignored += 1;
            return false;
        }
        self.pending = Some((now.saturating_add(duration), op));
        self.advance(now);
        true
    }
    pub fn program(&mut self, now: u64, page: Page) -> bool {
        if page.empty {
            self.events.ignored += 1;
            return false;
        }
        self.begin(now, self.timing.page, Operation::Program(page))
    }
    pub fn erase(&mut self, now: u64, address: u32, kind: Erase) -> bool {
        let size = kind.size();
        self.begin(
            now,
            self.timing.duration(kind),
            Operation::Erase {
                start: (address as usize) & (SIZE - size),
                kind,
            },
        )
    }
    pub fn advance(&mut self, now: u64) -> bool {
        let Some(at) = self.deadline() else {
            return false;
        };
        if at > now {
            return false;
        }
        let (_, operation) = self.pending.take().expect("scheduled array operation");
        self.enabled = false;
        let changed = match operation {
            Operation::Program(page) => {
                self.events.programs += 1;
                let cells = &mut Arc::make_mut(&mut self.bytes)[page.start..page.start + PAGE];
                let mut count = 0;
                for (cell, &value) in cells.iter_mut().zip(page.lanes.iter()) {
                    let old = *cell;
                    *cell &= value;
                    count += u64::from(old != *cell)
                }
                count
            }
            Operation::Erase { start, kind } => {
                self.events.erases += 1;
                let cells = &mut Arc::make_mut(&mut self.bytes)[start..start + kind.size()];
                let count = cells.iter().filter(|&&v| v != 0xff).count() as u64;
                cells.fill(0xff);
                count
            }
        };
        if changed != 0 {
            self.events.last_change = Some(at);
            self.events.changed_bytes += changed;
        }
        true
    }
}
