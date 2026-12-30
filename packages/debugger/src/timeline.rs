//! A bounded host observation history, reusable with any event type.
//! Device time can precede the CPU boundary where the host observes it.
use super::Position;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record<T> {
    pub sequence: u64,
    pub tick: u64,
    pub boundary: Position,
    pub event: T,
}
#[derive(Debug, Clone, Default)]
pub struct Timeline<T> {
    limit: usize,
    total: u64,
    rows: VecDeque<Record<T>>,
}
impl<T> Timeline<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            total: 0,
            rows: VecDeque::new(),
        }
    }
    pub fn limit(&self) -> usize {
        self.limit
    }
    pub fn total(&self) -> u64 {
        self.total
    }
    pub fn dropped(&self) -> u64 {
        self.total - self.rows.len() as u64
    }
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        if self.rows.len() > limit {
            self.rows.drain(..self.rows.len() - limit);
        }
    }
    pub fn push(&mut self, tick: u64, boundary: Position, event: T) {
        if self.limit == 0 {
            return;
        }
        self.total += 1;
        if self.rows.len() == self.limit {
            self.rows.pop_front();
        }
        self.rows.push_back(Record {
            sequence: self.total,
            tick,
            boundary,
            event,
        });
    }
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = &Record<T>> + ExactSizeIterator {
        self.rows.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resizing_keeps_the_latest_records_and_rewind_restores_sequence_numbers() {
        let mut h = Timeline::new(3);
        let pos = Position {
            pc: 12,
            tick: 300,
            retired: 9,
        };
        for i in 0..5 {
            h.push(100 + i, pos, i)
        }
        let mut fork = h.clone();
        h.set_limit(2);
        h.push(202, pos, 8);
        assert_eq!((h.total(), h.dropped()), (6, 4));
        assert_eq!(h.rows().map(|r| r.event).collect::<Vec<_>>(), [4, 8]);
        assert_eq!((fork.total(), fork.dropped()), (5, 2));
        fork.set_limit(0);
        fork.push(9, pos, 9);
        assert_eq!((fork.total(), fork.dropped()), (5, 5));
        fork.set_limit(1);
        fork.push(200, pos, 7);
        let row = fork.rows().next().unwrap();
        assert_eq!((row.tick, row.sequence, row.boundary.tick), (200, 6, 300));
    }
}
