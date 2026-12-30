use crate::{interrupts::Interrupts, registers::Registers};
use can::Frame;

const BASE: u32 = 0xfffc4000;
const MB: u32 = BASE + 128;
#[derive(Default)]
pub(crate) struct FlexCan {
    received: Vec<(u32, u32, u32, u32)>,
    tx: Vec<(u32, u64)>,
}
impl FlexCan {
    pub(super) fn accept(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        f: Frame,
        now: u64,
    ) -> bool {
        if r.word(BASE) & 0x89000000 != 0 {
            return false;
        }
        let id = u32::from(f.id()) << 18;
        // [MODEL CAN-02] This revision models standard mailbox reception.
        // Consult the programmed filters, never the application image.
        for i in 0..64u32 {
            let p = MB + i * 16;
            if (r.word(p) >> 24) & 15 != 4 {
                continue;
            }
            let filter = r.word(p + 4);
            let mask = r.word(BASE + 0x880 + i * 4) & 0x1ffc0000;
            let bit = 1 << (i & 31);
            let flags = BASE + if i < 32 { 48 } else { 44 };
            let enable = r.word(flags - 8) & bit != 0;
            if ((filter ^ id) & if enable { mask } else { 0x1ffc0000 }) != 0 {
                continue;
            }
            if r.word(flags) & bit != 0 {
                continue;
            }
            let bytes = f.padded();
            self.received.push((p, flags, bit, filter));
            r.put(
                p,
                0x02000000 | ((f.data().len() as u32) << 16) | ((now / 128) as u32 & 65535),
            );
            r.put(p + 4, id);
            r.put(p + 8, u32::from_be_bytes(bytes[..4].try_into().unwrap()));
            r.put(p + 12, u32::from_be_bytes(bytes[4..].try_into().unwrap()));
            r.put(flags, r.word(flags) | bit);
            if enable {
                irq.raise(if i < 32 { 88 } else { 93 })
            }
            return true;
        }
        false
    }
    pub(super) fn unlock(&mut self, r: &mut Registers) {
        self.received.retain(|&(p, flags, bit, filter)| {
            if r.word(flags) & bit != 0 {
                return true;
            }
            if r.word(p) >> 24 & 15 == 2 {
                r.put(p, 0x04000000);
                r.put(p + 4, filter)
            }
            false
        });
    }
    pub(super) fn deadline(&self) -> u64 {
        self.tx
            .iter()
            .map(|(_, due)| *due)
            .min()
            .unwrap_or(u64::MAX)
    }
    pub(super) fn start(&mut self, r: &Registers, p: u32, now: u64) {
        self.tx.retain(|(addr, _)| *addr != p);
        if r.word(p) >> 24 & 15 == 12 {
            // [MODEL CAN-03] 500 kbit/s nominal duration per mailbox. No wire
            // contention, receiver ACK failure, retransmission or bus-off yet.
            let length = (r.word(p) >> 16 & 15).min(8);
            self.tx.push((p, now + u64::from(55 + 9 * length) * 128));
        }
    }
    pub(super) fn advance(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        now: u64,
    ) -> Vec<Frame> {
        let mut out = Vec::new();
        self.tx.retain(|&(p, due)| {
            if due > now {
                return true;
            }
            let cs = r.word(p);
            if (cs >> 24) & 15 != 12 || r.word(BASE) & 0x89000000 != 0 {
                return false;
            }
            let id = r.word(p + 4) >> 18;
            let bytes =
                ((u64::from(r.word(p + 8)) << 32) | u64::from(r.word(p + 12))).to_be_bytes();
            if let Ok(f) = Frame::new(id as u16, &bytes[..((cs >> 16 & 15) as usize).min(8)]) {
                out.push(f)
            }
            r.put(
                p,
                (cs & 0xf0ff0000) | 0x08000000 | ((now / 128) as u32 & 65535),
            );
            let i = (p - MB) / 16;
            let bit = 1 << (i & 31);
            let flags = BASE + if i < 32 { 48 } else { 44 };
            r.put(flags, r.word(flags) | bit);
            if r.word(flags - 8) & bit != 0 {
                irq.raise(if i < 32 { 88 } else { 93 })
            }
            false
        });
        out
    }
}
