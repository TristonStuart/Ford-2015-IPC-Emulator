//! CAN sampler, PXD10RM chapter 7. This peripheral samples the wire even
//! when the selected FlexCAN controller is disabled or ignores the ID.
use crate::{REFERENCE_HZ, registers::Registers};
use can::{Channel, Transmission};
use e200::Width;
pub(super) const BASE: u32 = 0xffe70000;
const DONE: u32 = 1 << 15;
const BUSY: u32 = 1 << 14;
const IRC: u32 = 1 << 13;
const FIRST: u32 = 1 << 9;
const ON: u32 = 1;
const NEVER: u64 = u64::MAX;
pub(super) fn handles(a: u32, w: Width) -> bool {
    (BASE..=BASE + 48).contains(&a) && a & 3 == 0 && w == Width::Word
}
#[derive(Clone)]
pub(super) struct Sampler {
    pub due: u64,
    skip: bool,
    data: [u32; 12],
}
impl Default for Sampler {
    fn default() -> Self {
        Self {
            due: NEVER,
            skip: false,
            data: [0; 12],
        }
    }
}
impl Sampler {
    pub fn write(&mut self, r: &mut Registers, a: u32, v: u32) -> bool {
        if a != BASE {
            if r.word(BASE) & ON != 0 {
                return false;
            }
            r.put(a, v);
            return true;
        }
        if v & ON != 0 && (v >> 6) & 7 > 4 {
            return false;
        }
        if v & ON == 0 {
            self.due = NEVER;
            r.put(BASE, v & 0x3fe);
        } else if r.word(BASE) & ON == 0 {
            self.skip = v & FIRST == 0;
            r.put(BASE, v & 0x3ff | IRC);
        }
        true
    }
    pub fn start(
        &mut self,
        r: &mut Registers,
        channel: Channel,
        tx: Transmission,
        local_start: u64,
    ) {
        let ctrl = r.word(BASE);
        if ctrl & (ON | DONE | BUSY) != ON {
            return;
        }
        let port = match (ctrl >> 6) & 7 {
            0 | 3 => Channel::Can0,
            _ => Channel::Can1,
        };
        if channel != port {
            return;
        }
        if self.skip {
            self.skip = false;
            return;
        }
        // [MODEL CAN-07] Use the serialized digital signal and nominal
        // IRC. Treat levels after EOF as recessive, with no analog noise.
        let symbols = tx.wire_levels();
        let span = 4 * u64::from(1 + ((ctrl >> 1) & 31));
        self.data.fill(0);
        for i in 0..384 {
            let bit = (i as u64 * span * u64::from(tx.rate) / REFERENCE_HZ) as usize;
            if symbols.get(bit).copied().unwrap_or(true) {
                self.data[i / 32] |= 1 << (31 - i % 32);
            }
        }
        r.put(BASE, ctrl | BUSY);
        self.due = local_start.saturating_add(384 * span);
    }
    pub fn advance(&mut self, r: &mut Registers, time: u64) {
        if self.due == NEVER || self.due > time {
            return;
        }
        self.due = NEVER;
        for (i, word) in self.data.iter().enumerate() {
            r.put(BASE + 4 + 4 * i as u32, *word);
        }
        r.put(BASE, (r.word(BASE) & !BUSY) | DONE);
    }
}
