use display::{Scanout, render};
use std::collections::BTreeMap;

struct Panel {
    registers: BTreeMap<u32, u32>,
    source: Vec<u8>,
}
impl Panel {
    fn new(control: u32, source: Vec<u8>) -> Self {
        Self {
            registers: BTreeMap::from([
                (0x1d0, 0x4001),
                (0x1d8, 1 << 16 | 1),
                (0x1d4, 0x101010),
                (0, 1 << 16 | 4),
                (8, 64),
                (12, control | 1 << 31),
            ]),
            source,
        }
    }
    fn colors(&self) -> Vec<[u8; 3]> {
        let f = render(self).unwrap();
        f.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect()
    }
}
impl Scanout for Panel {
    fn register(&self, offset: u32) -> u32 {
        self.registers.get(&offset).copied().unwrap_or(0)
    }
    fn pixels(&self, addr: u32) -> Option<&[u8]> {
        (addr == 64).then_some(&self.source)
    }
}

#[test]
fn selected_rgb_blends_but_other_pixels_are_opaque() {
    let mut p = Panel::new(0x08050005, [255, 0, 0, 0, 255, 0].repeat(2));
    p.registers.extend([(16, 0xff0000), (20, 0xff0000)]);
    // Red selected, alpha 128. Eq. 12-57 normalizes by >>8 and +1.
    assert_eq!(&p.colors()[..2], &[[136, 8, 8], [0, 255, 0]]);
    p.registers.insert(12, 0x88050006);
    assert_eq!(&p.colors()[..2], &[[16, 16, 16], [8, 136, 8]]);
}

#[test]
fn argb_per_pixel_and_combined_alpha_have_different_results() {
    let mut p = Panel::new(0x00060001, [255, 24, 12, 6, 0, 255, 255, 255].repeat(2));
    assert_eq!(&p.colors()[..2], &[[24, 12, 6], [16, 16, 16]]);
    p.registers.insert(12, 0x80060002);
    assert_eq!(&p.colors()[..2], &[[16, 16, 16], [16, 16, 16]]);
    p.registers.insert(12, 0x80060000);
    assert_eq!(&p.colors()[..2], &[[24, 12, 6], [255, 255, 255]]);
}

#[test]
fn masks_support_preblended_paper_and_foreground_only() {
    let mut p = Panel::new(0x0ff80000, vec![0, 255, 0, 255]);
    p.registers.extend([(0x250, 0xff0000), (0x254, 0x00ff00)]);
    assert_eq!(&p.colors()[..2], &[[0, 255, 0], [255, 0, 0]]);
    p.registers.insert(12, 0x8ff80006);
    assert_eq!(&p.colors()[..2], &[[16, 16, 16], [255, 0, 0]]);
    p.source = vec![0xf0, 0xf0];
    p.registers.insert(12, 0x8ff70006);
    assert_eq!(&p.colors()[..2], &[[16, 16, 16], [255, 0, 0]]);
}

#[test]
fn luminance_offsets_are_signed_and_saturate_each_channel() {
    let mut p = Panel::new(0x000a0000, vec![64, 192, 0, 128]);
    p.registers.insert(0x1d4, 0xff8040);
    assert_eq!(
        &p.colors()[..4],
        &[[255, 192, 128], [191, 64, 0], [255, 128, 64], [127, 0, 0]]
    );
    p.source = vec![0xc4, 0x80];
    p.registers.insert(12, 0x80090000);
    assert_eq!(
        &p.colors()[..4],
        &[[255, 192, 128], [191, 64, 0], [255, 128, 64], [127, 0, 0]]
    );
}

#[test]
fn internal_tile_repeats_from_the_selected_direct_color_words() {
    let mut p = Panel::new(0x60000030, vec![]);
    p.registers.extend([
        (0x1d8, 2 << 16 | 2),
        (0, 2 << 16 | 32),
        (8, 0),
        (24, 1 << 16 | 1),
    ]);
    for i in 0..16 {
        p.registers.insert(0x2000 + (3 + i) * 4, 0xff0000 | i);
    }
    for (n, c) in p.colors().iter().enumerate() {
        assert_eq!(*c, [255, 0, (n % 16) as u8])
    }
    p.registers.insert(12, 0xe0007ff0);
    assert_eq!(render(&p).unwrap().skipped, 1);
}

#[test]
fn cursor_lines_are_word_aligned_and_gamma_applies_before_negation() {
    let mut p = Panel::new(0, vec![]);
    p.registers.extend([
        (12, 0),
        (0x1d8, 2 << 16 | 3),
        (0x1c0, 2 << 16 | 33),
        (0x1c4, 2),
        (0x1c8, 0x80010203),
        (0x400, 1),
        (0x404, 1),
        (0x408, 2),
        (0x40c, u32::MAX),
    ]);
    let pixels = p.colors();
    for (n, pixel) in pixels.iter().enumerate() {
        assert_eq!(
            *pixel,
            if [2, 34, 51, 82].contains(&n) {
                [1, 2, 3]
            } else {
                [16; 3]
            }
        );
    }
    p.registers.extend([
        (0x1d0, 0x4005),
        (0x1e4, 32),
        (0x804, 10),
        (0xc08, 20),
        (0x100c, 30),
    ]);
    assert_eq!(p.colors()[2], [245, 235, 225]);
    assert_eq!(render(&p).unwrap().non_background, 4)
}

#[test]
fn a_full_blend_stack_keeps_the_lowest_active_plane_opaque() {
    let mut p = Panel::new(0x00060002, [0, 255, 0, 0].repeat(4));
    p.registers
        .extend([(28, 1 << 16 | 4), (36, 64), (40, 0x80060002)]);
    assert_eq!(p.colors()[0], [255, 0, 0]);
    p.registers.insert(0x1d0, 0x304001);
    assert_eq!(p.colors()[0], [16; 3])
}

#[test]
fn full_field_range_extends_above_the_old_host_size_limit() {
    let mut p = Panel::new(0, vec![]);
    p.registers.extend([(12, 0), (0x1d8, 513 << 16 | 65)]);
    let f = render(&p).unwrap();
    assert_eq!(
        (f.width, f.height, f.rgba.len()),
        (1040, 513, 1040 * 513 * 4)
    );
}
