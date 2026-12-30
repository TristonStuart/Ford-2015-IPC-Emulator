//! Bounded, passive program-counter observations. Classification belongs
//! to the caller, so the same observer can be used with a different board.

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    pub first: Option<(u64, u32)>,
    pub last: Option<(u64, u32)>,
    pub entries: u64,
    pub attempts: u64,
    pub retired: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regions<const N: usize> {
    previous: Option<usize>,
    rows: [Activity; N],
}
impl<const N: usize> Default for Regions<N> {
    fn default() -> Self {
        Self {
            previous: None,
            rows: [Activity::default(); N],
        }
    }
}
impl<const N: usize> Regions<N> {
    pub fn observe(&mut self, region: usize, pc: u32, tick: u64, retired: bool) {
        let Some(row) = self.rows.get_mut(region) else {
            self.previous = None;
            return;
        };
        row.first.get_or_insert((tick, pc));
        row.last = Some((tick, pc));
        row.attempts += 1;
        row.retired += u64::from(retired);
        if self.previous != Some(region) {
            row.entries += 1;
            self.previous = Some(region)
        }
    }
    pub fn rows(&self) -> &[Activity; N] {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn records_failed_attempts_and_only_counts_region_transitions_as_entries() {
        let mut t = Regions::<2>::default();
        t.observe(0, 0x100, 0, true);
        t.observe(0, 0x102, 8, true);
        t.observe(1, 0x200, 16, false);
        t.observe(0, 0x100, 16, true);
        let [a, b] = *t.rows();
        assert_eq!((a.attempts, a.retired, a.entries), (3, 3, 2));
        assert_eq!(a.first, Some((0, 0x100)));
        assert_eq!(a.last, Some((16, 0x100)));
        assert_eq!((b.attempts, b.retired, b.entries), (1, 0, 1))
    }
}
