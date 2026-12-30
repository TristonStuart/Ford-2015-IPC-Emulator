use crate::registers::{INTC, Registers};
use e200::Width;

#[derive(Default)]
pub(crate) struct Interrupts {
    pending: Vec<u16>,
    stack: Vec<u32>,
}
impl Interrupts {
    pub(crate) fn raise(&mut self, vector: u16) {
        if !self.pending.contains(&vector) {
            self.pending.push(vector)
        }
    }
    pub(crate) fn clear(&mut self, vector: u16) {
        self.pending.retain(|v| *v != vector)
    }
    pub(crate) fn end(&mut self, r: &mut Registers) {
        if let Some(p) = self.stack.pop() {
            r.put(INTC + 8, p)
        }
    }
    pub(crate) fn next(&mut self, r: &mut Registers) -> Option<u16> {
        if self.pending.is_empty() {
            return None;
        }
        let previous = r.word(INTC + 8) & 15;
        let mut highest = previous;
        let mut best = None;
        for (index, &n) in self.pending.iter().enumerate() {
            let p = r.read(INTC + 64 + u32::from(n), Width::Byte) & 15;
            if p > highest {
                highest = p;
                best = Some(index)
            }
        }
        let n = self.pending.remove(best?);
        self.stack.push(previous);
        r.put(INTC + 8, highest);
        Some(n)
    }
}
