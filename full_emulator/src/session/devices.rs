//! Passive device observations shared by sessions, scripts and the desktop.
//! No instruction fetch, bus read, event acknowledgement or clock advance.
use ipc_core::{Width, fr33::Board};
use std::{
    fmt::Display,
    io::{self, Write},
};

struct Capture<'a> {
    board: &'a Board,
    header: &'a mut Vec<u8>,
    layout: Vec<u8>,
}
impl Capture<'_> {
    fn record(
        &mut self,
        group: &str,
        name: impl Display,
        a: u32,
        bits: u32,
        value: Option<u32>,
    ) -> io::Result<()> {
        if !self.layout.is_empty() {
            self.layout.push(b',');
        }
        write!(self.layout, "{group}@{name}@{a}@{bits}")?;
        if let Some(v) = value {
            write!(self.header, " {name}={v}")?;
        }
        Ok(())
    }
    fn gate(&mut self, group: &str, name: impl Display, index: u8) -> io::Result<()> {
        let level = self
            .board
            .peripherals()
            .peripheral_active(index)
            .map(u32::from);
        self.record(group, format_args!("GATE_{name}"), 0, 1, level)
    }
    fn reg(&mut self, group: &str, name: impl Display, a: u32, width: Width) -> io::Result<()> {
        self.record(group, name, a, 8 * width as u32, self.board.peek(a, width))
    }
    fn words(
        &mut self,
        group: &str,
        unit: impl Display,
        base: u32,
        rows: &[(u32, &str)],
    ) -> io::Result<()> {
        for (offset, name) in rows {
            self.reg(
                group,
                format_args!("{unit}_{name}"),
                base + offset,
                Width::Word,
            )?;
        }
        Ok(())
    }
}

// [OBSERVER DEV-01] Named observations for the current FR33 register
// map. These labels describe part of the machine, never the set of
// operations a guest can issue. A missing value stays absent, even when
// the numeric value zero would be a legitimate reset state.
pub(super) fn append(header: &mut Vec<u8>, board: &Board) -> io::Result<()> {
    let mut c = Capture {
        board,
        header,
        layout: Vec::with_capacity(3072),
    };
    for (name, a) in [
        ("RGM_FES", 0xc3fe4000),
        ("RGM_DES", 0xc3fe4002),
        ("RGM_FERD", 0xc3fe4004),
    ] {
        c.reg("Reset", name, a, Width::Half)?;
    }
    c.words(
        "Reset",
        "ME",
        0xc3fdc000,
        &[(0, "GS"), (8, "ME"), (12, "IS"), (20, "IMTS")],
    )?;
    c.words(
        "Reset",
        "WKPU",
        0xc3f94000,
        &[(0x14, "WISR"), (0x18, "IRER"), (0x1c, "WRER")],
    )?;
    c.words("Reset", "INTC", 0xfff48000, &[(8, "CPR"), (16, "IACKR")])?;
    for n in 0..2 {
        c.gate("Timers", format_args!("EMIOS{n}"), 72 + n)?;
        c.words(
            "Timers",
            format_args!("EMIOS{n}"),
            0xc3fa0000 + 0x4000 * u32::from(n),
            &[(0, "MCR"), (4, "GFLAG"), (8, "OUDIS"), (12, "UCDIS")],
        )?;
    }
    c.gate("PIT", "PIT", 92)?;
    c.reg("PIT", "PIT_MCR", 0xc3ff0000, Width::Word)?;
    for n in 0..4 {
        c.words(
            "PIT",
            format_args!("PIT{n}"),
            0xc3ff0100 + 16 * n,
            &[(0, "LDVAL"), (4, "CVAL"), (8, "TCTRL"), (12, "TFLG")],
        )?;
    }
    for n in 0..2 {
        c.gate("CAN", format_args!("CAN{n}"), 16 + n)?;
        c.words(
            "CAN",
            format_args!("CAN{n}"),
            0xfffc0000 + 0x4000 * u32::from(n),
            &[
                (0, "MCR"),
                (4, "CTRL"),
                (8, "TIMER"),
                (28, "ECR"),
                (32, "ESR"),
                (0x24, "IMRH"),
                (0x28, "IMRL"),
                (0x2c, "IFRH"),
                (0x30, "IFRL"),
            ],
        )?;
    }
    c.gate("ADC", "ADC", 32)?;
    c.words(
        "ADC",
        "ADC",
        0xffe00000,
        &[
            (0, "MCR"),
            (4, "MSR"),
            (0x10, "ISR"),
            (0x18, "CEOCFR1"),
            (0x1c, "CEOCFR2"),
            (0x20, "IMR"),
            (0x28, "CIMR1"),
            (0x2c, "CIMR2"),
            (0x30, "WTISR"),
            (0x34, "WTIMR"),
            (0x40, "DMAE"),
            (0x48, "DMAR1"),
            (0x4c, "DMAR2"),
            (0x98, "CTR1"),
            (0x9c, "CTR2"),
            (0xa8, "NCMR1"),
            (0xac, "NCMR2"),
            (0xb8, "JCMR1"),
            (0xbc, "JCMR2"),
            (0xc4, "DSDR"),
            (0xc8, "PDEDR"),
        ],
    )?;
    for n in 0..4 {
        c.reg(
            "ADC",
            format_args!("ADC_TRC{n}"),
            0xffe00050 + 4 * n,
            Width::Word,
        )?;
        c.reg(
            "ADC",
            format_args!("ADC_THRHLR{n}"),
            0xffe00060 + 4 * n,
            Width::Word,
        )?;
    }
    for ch in (32..=41).chain(43..=48).chain(64..=71) {
        c.reg(
            "Inputs",
            format_args!("ADC_CDR{ch}"),
            0xffe00100 + 4 * ch,
            Width::Word,
        )?;
    }
    c.header.extend_from_slice(b" deviceMap=");
    c.header.extend_from_slice(&c.layout);
    Ok(())
}
