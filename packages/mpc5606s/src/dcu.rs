//! Display control unit. The guest controls the pixel clock, porches,
//! synchronization, line threshold and interrupt masks (PXD10RM ch. 12).
//! Pixel composition belongs to the passive display package.
mod registers;
mod validation;
use crate::{
    clocks::{Clock, REFERENCE_HZ},
    interrupts::Interrupts,
    registers::{DCU, Registers},
};
use registers::*;
pub(crate) use registers::{handles, initialize};

const VSYNC: u32 = 1;
const LS_BF_VS: u32 = 4;
const VS_BLANK: u32 = 8;
const PROG_END: u32 = 1 << 10;
const DMA_FINISH: u32 = 1 << 14;
const TIMING_FLAGS: u32 = VSYNC | LS_BF_VS | VS_BLANK | PROG_END | DMA_FINISH;

/// Active timing expressed in panel clocks. No rounded frequency is
/// used to schedule interrupts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raster {
    pub source_hz: u32,
    pub divisor: u32,
    pub width: u32,
    pub height: u32,
    pub line_pixels: u32,
    pub lines: u32,
}

impl Raster {
    pub fn refresh_hz(self) -> f64 {
        self.source_hz as f64 / self.divisor as f64 / self.line_pixels as f64 / self.lines as f64
    }
}

#[derive(Default, Clone, Copy)]
struct Edge {
    line: u32,
    flags: u32,
}

#[derive(Clone)]
struct Frame {
    timing: Raster,
    edges: [Edge; 5],
    index: usize,
}

fn active(r: &Registers) -> bool {
    let mode = r.word(DCU + MODE);
    // [MODEL LCD-04] A panel requesting an external PDI signal waits
    // for it, rather than silently using the internal timing.
    mode & 0x4000 != 0 && (mode & 3 == 3 || mode & 0x2083 == 1)
}

impl Frame {
    fn new(r: &Registers, source: Clock) -> Option<Self> {
        let size = r.word(DCU + SIZE);
        let width = (size & 255) * 16;
        let height = size >> 16;
        let fields = |offset| {
            let v = r.word(DCU + offset);
            ((v >> 22) & 511, (v >> 11) & 511, v & 511)
        };
        let (hb, hs, hf) = fields(H);
        let (vb, vs, vf) = fields(V);
        if width == 0 || height == 0 || hs == 0 || vs == 0 {
            return None;
        }
        let first = vb.max(1) + vs;
        let blank = first + height;
        let lines = blank + vf.max(1);
        let lead = r.word(DCU + THRESHOLD) >> 16;
        let timing = Raster {
            source_hz: source.hz,
            divisor: source.divisor * (r.word(DCU + DIV) + 1),
            width,
            height,
            line_pixels: width + hb.max(1) + hs + hf.max(1),
            lines,
        };
        // [ASSUMPTION LCD-01] Section 12.5.1 places LS_BF_VS relative
        // to blanking. Without memory-bus contention measurements, use
        // the final active line for DMA completion. Keep coincident
        // signals at the same timestamp.
        let mut edges = [
            Edge {
                line: first - 1,
                flags: PROG_END,
            },
            Edge {
                line: blank - 1,
                flags: DMA_FINISH,
            },
            Edge {
                line: blank,
                flags: VS_BLANK,
            },
            Edge {
                line: blank.saturating_sub(lead),
                flags: if lead <= blank { LS_BF_VS } else { 0 },
            },
            Edge {
                line: lines,
                flags: VSYNC,
            },
        ];
        edges.sort_unstable_by_key(|e| e.line);
        Some(Self {
            timing,
            edges,
            index: 0,
        })
    }
}

#[derive(Clone)]
pub(crate) struct ScanClock {
    source: Clock,
    frame: Option<Frame>,
    latched: Box<[u8; 0x4000]>,
    pub(super) selection: validation::Selection,
    last: u64,
    next: u64,
    // Remainder in undivided source clocks times REFERENCE_HZ.
    // Negative after rounding up a deadline. Carry across line and
    // frame boundaries to avoid drift on a non-integral ratio.
    remaining: i128,
}
impl Default for ScanClock {
    fn default() -> Self {
        Self {
            source: Clock::OFF,
            frame: None,
            latched: Box::new([0; 0x4000]),
            selection: Default::default(),
            last: 0,
            next: u64::MAX,
            remaining: 0,
        }
    }
}
impl ScanClock {
    pub(super) fn deadline(&self) -> u64 {
        self.next
    }
    pub(super) fn register(&self, offset: u32) -> u32 {
        if offset & 3 != 0 || offset > 0x3ffc {
            return 0;
        }
        let at = offset as usize;
        u32::from_be_bytes(self.latched[at..at + 4].try_into().unwrap())
    }
    pub(super) fn raster(&self) -> Option<Raster> {
        self.frame.as_ref().map(|f| f.timing)
    }
    fn settle(&mut self, now: u64) {
        self.remaining -= i128::from(now.saturating_sub(self.last)) * i128::from(self.source.hz);
        self.last = now;
    }
    fn schedule(&mut self) {
        self.next = if self.source.hz == 0 || self.frame.is_none() {
            u64::MAX
        } else {
            let delta = (self.remaining.max(0) as u128).div_ceil(u128::from(self.source.hz));
            self.last
                .saturating_add(delta.try_into().unwrap_or(u64::MAX))
        }
    }
    pub(super) fn clock(&mut self, source: Clock, now: u64) {
        if source == self.source {
            return;
        }
        if let Some(f) = &mut self.frame {
            f.timing.source_hz = source.hz;
            f.timing.divisor = f.timing.divisor / self.source.divisor * source.divisor;
            self.settle(now);
            self.remaining =
                self.remaining * i128::from(source.divisor) / i128::from(self.source.divisor);
        }
        self.source = source;
        self.schedule()
    }
    fn next_line(&mut self, from: u32) {
        let f = self.frame.as_ref().unwrap();
        let lines = f.edges[f.index].line - from;
        self.remaining += i128::from(lines)
            * i128::from(f.timing.line_pixels)
            * i128::from(f.timing.divisor)
            * i128::from(REFERENCE_HZ);
        self.schedule();
    }
    fn start(&mut self, r: &mut Registers) {
        self.frame = None;
        self.next = u64::MAX;
        if !active(r) {
            return;
        }
        let Some(f) = Frame::new(r, self.source) else {
            r.put(DCU + ERR, r.word(DCU + ERR) | 1 << 16);
            return;
        };
        self.frame = Some(f);
        self.next_line(0);
    }
    pub(super) fn write(
        &mut self,
        r: &mut Registers,
        irq: &mut Interrupts,
        a: u32,
        v: u32,
        now: u64,
    ) {
        let offset = a - DCU;
        if offset == MODE && v & SW_RESET != 0 {
            reset(r);
            self.frame = None;
            self.next = u64::MAX;
            self.latched.fill(0);
            self.selection = Default::default();
        } else {
            store(r, a, v);
            if self.frame.is_none() && matches!(offset, MODE | H | V | SIZE | DIV) {
                self.last = now;
                self.remaining = 0;
                self.start(r);
            }
            if offset == MODE && !active(r) && self.source.hz == 0 {
                self.frame = None;
            }
        }
        pending(r, irq)
    }
    pub(super) fn advance(&mut self, r: &mut Registers, irq: &mut Interrupts, now: u64) -> bool {
        self.settle(now);
        let f = self.frame.as_mut().unwrap();
        let edge = f.edges[f.index];
        if edge.flags & PROG_END != 0 {
            self.selection.latch(r);
            r.copy_panel(&mut self.latched)
        }
        r.put(DCU + STATUS, r.word(DCU + STATUS) | edge.flags);
        if edge.flags & VSYNC != 0 {
            self.start(r);
        } else {
            f.index += 1;
            self.next_line(edge.line);
        }
        pending(r, irq);
        edge.flags & DMA_FINISH != 0
    }
}
