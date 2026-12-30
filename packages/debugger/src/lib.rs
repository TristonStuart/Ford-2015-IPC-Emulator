//! Passive instruction observation. Applications choose labels. The observer
//! has no bus, mutable CPU reference, or instruction-control callback.
use e200::Registers;
mod regions;
mod stops;
pub mod timeline;
pub use regions::{Activity, Regions};
pub use timeline::{Record, Timeline};
mod symbols;
pub use stops::{Control, Hit, Position, Target};
pub use symbols::AJ_SYMBOLS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub pc: u32,
    pub name: String,
    pub instruction: u64,
    pub cycle: u64,
}
#[derive(Clone)]
pub struct Trace {
    targets: Vec<(u32, String)>,
    pub visits: Vec<Visit>,
}
impl Trace {
    pub fn new(labels: &[(u32, &str)]) -> Self {
        Self {
            targets: labels.iter().map(|(a, s)| (*a, s.to_string())).collect(),
            visits: vec![],
        }
    }
    /// Record first visits. A label is a hint supplied by the observer,
    /// never a test of successful completion.
    #[inline]
    pub fn observe(&mut self, r: &Registers, retired: u64, cycle: u64) {
        if let Some(i) = self.targets.iter().position(|(pc, _)| *pc == r.pc) {
            let (pc, name) = self.targets.swap_remove(i);
            self.visits.push(Visit {
                pc,
                name,
                instruction: retired + 1,
                cycle,
            });
        }
    }
}
