//! PXD10RM chapter 3 pad assignments and Table 37-12 input selectors.
//! PSMI selects an input independently of the PCR output function.
use crate::{gpio::SIUL, registers::Registers};
use e200::Width;
const PCR: u32 = SIUL + 0x40;
const PSMI: u32 = SIUL + 0x500;
const INPUT: u32 = SIUL + 0x800;

// Row order is the numeric PSMI value. Each tuple is (pad, PCR PA).
type Pad = (u8, u8);
const A: [&[Pad]; 16] = [
    &[(69, 3), (91, 2), (98, 3)],
    &[(15, 2), (68, 3), (75, 1)],
    &[(14, 2), (67, 3), (74, 1)],
    &[(13, 2), (66, 3), (73, 1)],
    &[(12, 2), (65, 3), (71, 1)],
    &[(11, 2), (64, 3), (70, 1)],
    &[(63, 3), (132, 2)],
    &[(6, 2), (62, 3), (131, 2)],
    &[(7, 2), (27, 3), (80, 1)],
    &[(5, 2), (122, 2)],
    &[(4, 2), (121, 2)],
    &[(3, 2), (120, 2)],
    &[(2, 2), (119, 2)],
    &[(1, 2), (71, 3), (112, 3)],
    &[(0, 2), (70, 3), (111, 3)],
    &[(26, 3), (98, 1)],
];
const B: [&[Pad]; 8] = [
    &[(53, 3), (82, 1), (103, 2)],
    &[(52, 3), (90, 2), (117, 2)],
    &[(9, 2), (29, 2), (51, 3)],
    &[(28, 2), (50, 3), (88, 2)],
    &[(10, 2), (25, 2), (49, 3), (118, 2)],
    &[(24, 2), (48, 3), (89, 2)],
    &[(23, 2), (47, 3)],
    &[(8, 2), (46, 3), (81, 1)],
];
fn options(module: usize, n: usize) -> &'static [Pad] {
    if module == 0 { A[n - 8] } else { B[n - 16] }
}
fn config(r: &Registers, pad: u8) -> u32 {
    r.half(PCR + 2 * u32::from(pad))
}
pub(super) fn input(r: &Registers, module: usize, n: usize) -> bool {
    let select = PSMI + if module == 0 { 15 + n - 8 } else { 31 + n - 16 } as u32;
    let index = r.read(select, Width::Byte) as usize;
    options(module, n).get(index).is_some_and(|&(pad, _)| {
        config(r, pad) & 0x100 != 0 && r.read(INPUT + u32::from(pad), Width::Byte) != 0
    })
}
pub(super) fn output_route(r: &Registers, pad: u8) -> Option<(usize, usize)> {
    if pad >= 133 {
        return None;
    }
    let mode = ((config(r, pad) >> 10) & 3) as u8;
    if mode == 0 {
        return None;
    }
    for (i, rows) in [A.as_slice(), B.as_slice()].into_iter().enumerate() {
        if let Some(idx) = rows.iter().position(|opts| opts.contains(&(pad, mode))) {
            return Some((i, idx + 24 - rows.len()));
        }
    }
    None
}
