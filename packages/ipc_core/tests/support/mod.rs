//! Small synthetic VLE programs shared by board integration tests.
use images::{ImageSet, PBL_SIZE, Slot};

pub fn program(ops: &[u32], pc: u32) -> ImageSet {
    let mut pbl = vec![0xff; PBL_SIZE];
    pbl[..4].copy_from_slice(&0x005a005au32.to_be_bytes());
    pbl[4..8].copy_from_slice(&pc.to_be_bytes());
    for (off, n) in ops.iter().enumerate() {
        let start = 8 + off * 4;
        pbl[start..start + 4].copy_from_slice(&n.to_be_bytes())
    }
    let mut s = ImageSet::default();
    s.put(Slot::Pbl, &pbl).unwrap();
    s
}
pub fn literal(r: u32, value: u32) -> [u32; 2] {
    let encode = |n: u32| (n >> 11 & 31) << 16 | n & 2047;
    [
        0x7000e000 | (r << 21) | encode(value >> 16),
        0x7000c000 | (r << 21) | encode(value),
    ]
}
