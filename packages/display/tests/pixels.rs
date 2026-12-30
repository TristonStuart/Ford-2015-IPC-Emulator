use display::{Scanout, render};
struct Panel {
    cr: u32,
    bytes: Vec<u8>,
}
impl Scanout for Panel {
    fn register(&self, a: u32) -> u32 {
        match a {
            0x1d0 => 0x4001,
            0x1d8 => 0x10001,
            0 => 0x10002,
            8 => 64,
            12 => self.cr,
            0x2000 => 0xff0000,
            0x2004 => 0x00ff00,
            _ => 0,
        }
    }
    fn pixels(&self, address: u32) -> Option<&[u8]> {
        (address == 64).then_some(&self.bytes)
    }
}
#[test]
fn indexed_and_direct_rgb() {
    let p = Panel {
        cr: 0x80000000,
        bytes: vec![1],
    };
    assert_eq!(
        &render(&p).unwrap().rgba[..8],
        &[0, 255, 0, 255, 255, 0, 0, 255]
    );
    let p = Panel {
        cr: 0x80040000,
        bytes: vec![0xf8, 0, 0x07, 0xe0],
    };
    assert_eq!(
        &render(&p).unwrap().rgba[..8],
        &[255, 0, 0, 255, 0, 255, 0, 255]
    );
}
#[test]
fn incomplete_pixel_source_is_reported() {
    let p = Panel {
        cr: 0x80040000,
        bytes: vec![1],
    };
    let f = render(&p).unwrap();
    assert_eq!((f.skipped, f.layers, f.populated()), (1, 0, false))
}

#[test]
fn programmable_bars_ignore_layers_and_are_not_firmware_content() {
    struct Bars;
    impl Scanout for Bars {
        fn register(&self, offset: u32) -> u32 {
            match offset {
                0x1d0 => 0x4003,
                0x1d8 => 0x20001,
                0x1f4..=0x210 => 0xff000000 + ((offset - 0x1f4) / 4) * 0x10203,
                0x1d4 => 0,
                _ => panic!("color bars touched a layer"),
            }
        }
        fn pixels(&self, _: u32) -> Option<&[u8]> {
            panic!("test bars read system memory")
        }
    }
    let f = render(&Bars).unwrap();
    assert_eq!(
        (f.width, f.height, f.layers, f.non_background),
        (16, 2, 0, 28)
    );
    assert!(!f.populated());
    for (i, rgba) in f.rgba.as_chunks::<4>().0.iter().copied().enumerate() {
        let bar = (i % 16 / 2) as u8;
        assert_eq!(rgba, [bar, bar * 2, bar * 3, 255]);
    }
}
