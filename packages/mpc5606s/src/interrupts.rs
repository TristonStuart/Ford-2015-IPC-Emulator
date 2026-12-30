//! Interrupt controller, PXD10RM chapter 21. A software-vector read
//! acknowledges an offered interrupt. A passive peek must never do that.
use crate::registers::{INTC, Registers};
use e200::Width;

const CPR: u32 = INTC + 8;
const IACK: u32 = INTC + 16;
const SSCIR: u32 = INTC + 32;
const PSR: u32 = INTC + 64;
#[derive(Clone)]
struct Line {
    vector: u16,
    held: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Interrupts {
    pending: Vec<Line>,
    stack: Vec<u32>,
    offered: Option<(u16, u32)>,
    vector: u16,
    base: u32,
}

pub(super) fn hardware_vectors(r: &Registers) -> bool {
    r.word(INTC) & 1 != 0
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    (a & 3) + w as u32 <= 4 && matches!((a & !3) - INTC, 0 | 8 | 16 | 24 | 32 | 36 | 0x40..=0x10c)
}

impl Interrupts {
    pub(crate) fn raise(&mut self, vector: u16) {
        if !self.pending.iter().any(|line| line.vector == vector) {
            self.pending.push(Line { vector, held: true });
        }
    }
    /// [MODEL INTC-01] DMA, display and CAN still issue discrete pulses.
    /// Other sources remain asserted through acknowledge until deasserted.
    pub(crate) fn pulse(&mut self, vector: u16) {
        if !self.pending.iter().any(|line| line.vector == vector) {
            self.pending.push(Line {
                vector,
                held: false,
            });
        }
    }
    pub(crate) fn clear(&mut self, vector: u16) {
        self.pending.retain(|line| line.vector != vector);
    }
    fn update_vector(&self, r: &mut Registers) {
        let large = r.word(INTC) & 0x20 != 0;
        let bits = if large { 3 } else { 2 };
        r.put(
            IACK,
            (self.base & !(0x7ff << u32::from(large))) | (u32::from(self.vector) << bits),
        )
    }
    fn acknowledge(&mut self, r: &mut Registers) {
        if let Some((vector, priority)) = self.offered.take() {
            self.pending
                .retain(|line| line.vector != vector || line.held);
            self.stack.push(r.word(CPR) & 15);
            r.put(CPR, priority);
        }
    }
    pub(super) fn read(&mut self, r: &mut Registers, a: u32, width: Width) -> u32 {
        if a & !3 == IACK && !hardware_vectors(r) {
            self.acknowledge(r)
        }
        r.read(a, width)
    }
    pub(super) fn write(&mut self, r: &mut Registers, a: u32, width: Width, value: u32) {
        let word = a & !3;
        let shift = 8 * (4 - width as u32 - (a & 3));
        let next = (r.word(word) & !(width.mask() << shift)) | ((value & width.mask()) << shift);
        match word - INTC {
            0 => {
                r.put(INTC, next & 0x21);
                self.update_vector(r)
            }
            8 => r.put(CPR, next & 15),
            16 => {
                self.base = next & 0xfffff800;
                self.update_vector(r)
            }
            24 => {
                if let Some(priority) = self.stack.pop() {
                    r.put(CPR, priority)
                }
            }
            32 | 36 => {
                for i in 0..width as u32 {
                    let byte = value >> (8 * (width as u32 - i - 1));
                    let vector = (a + i - SSCIR) as u16;
                    if byte & 2 != 0 {
                        r.set(a + i, Width::Byte, 1);
                        self.raise(vector)
                    } else if byte & 1 != 0 {
                        r.set(a + i, Width::Byte, 0);
                        self.clear(vector)
                    }
                }
            }
            _ => r.put(
                word,
                next & if word == INTC + 0x10c {
                    0x0f0f0f00
                } else {
                    0x0f0f0f0f
                },
            ),
        }
    }
    pub(crate) fn next(&mut self, r: &mut Registers) -> Option<u16> {
        if self.pending.is_empty() || self.offered.is_some() {
            return None;
        }
        // [MODEL INTC-01] Instruction-boundary arbitration. Equal priority
        // selects the lower vector regardless of order of assertion.
        let threshold = r.word(CPR) & 15;
        let (vector, priority) = self
            .pending
            .iter()
            .map(|line| line.vector)
            .map(|n| (n, r.read(PSR + u32::from(n), Width::Byte) & 15))
            .filter(|&(_, p)| p > threshold)
            .max_by_key(|&(n, p)| (p, std::cmp::Reverse(n)))?;
        self.vector = vector;
        self.update_vector(r);
        self.offered = Some((vector, priority));
        if hardware_vectors(r) {
            self.acknowledge(r)
        }
        Some(vector)
    }
}
