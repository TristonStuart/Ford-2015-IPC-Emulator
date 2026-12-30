//! I²C master ports. PXD10RM ch. 20 and DMAMUX table 13-4. An unconnected
//! port sees no ACK on its ninth SCL edge. DMA requests are levels and are
//! withdrawn by a data register access, independent of the CPU interrupt.
use crate::{interrupts::Interrupts, registers::Registers};
use e200::Width;
use std::collections::BTreeMap;
pub(super) const BASE: u32 = 0xffe30000;
const DISABLE: u32 = 128;
const INTERRUPT: u32 = 64;
const MASTER: u32 = 32;
const TX: u32 = 16;
const RESTART: u32 = 4;
const DMA_ENABLE: u32 = 2;
const TCF: u32 = 128;
const BUSY: u32 = 32;
const LOST: u32 = 16;
const FLAG: u32 = 2;
const NACK: u32 = 1;
const NEVER: u64 = u64::MAX;
const VECTORS: [u16; 4] = [125, 126, 173, 174];
const DIVIDERS: [u16; 64] = [
    20, 22, 24, 26, 28, 30, 34, 40, 28, 32, 36, 40, 44, 48, 56, 68, 48, 56, 64, 72, 80, 88, 104,
    128, 80, 96, 112, 128, 144, 160, 192, 240, 160, 192, 224, 256, 288, 320, 384, 480, 320, 384,
    448, 512, 576, 640, 768, 960, 640, 768, 896, 1024, 1152, 1280, 1536, 1920, 1280, 1536, 1792,
    2048, 2304, 2560, 3072, 3840,
];
fn base(i: usize) -> u32 {
    BASE + 0x4000 * i as u32
}
pub(super) fn index(a: u32, w: Width) -> Option<usize> {
    if w == Width::Byte && (BASE..BASE + 0x10000).contains(&a) && (a & 0x3fff) <= 5 {
        Some(((a - BASE) >> 14) as usize)
    } else {
        None
    }
}
pub(super) fn initialize(r: &mut Registers) {
    for i in 0..4 {
        r.set(base(i) + 2, Width::Byte, DISABLE);
        r.set(base(i) + 3, Width::Byte, TCF);
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Activity {
    pub starts: u64,
    pub stops: u64,
    pub bytes: u64,
    pub nacks: u64,
    pub last_address: Option<u8>,
}
/// [ASSUMPTION I2C-01] No identified slave parts. An optional test
/// fixture emulates a byte-indexed device with an incrementing pointer.
/// The default board connects none. This is independent of Microwire.
#[derive(Clone)]
struct Device {
    data: [u8; 256],
    pointer: u8,
}
#[derive(Clone, Copy)]
enum Byte {
    Address(u8),
    Write(u8),
    Read,
}
#[derive(Clone)]
pub(super) struct Port {
    peers: BTreeMap<u8, Device>,
    pub stats: Activity,
    command: Option<Byte>,
    pub due: u64,
    address_next: bool,
    pointer_next: bool,
    selected: bool,
    request: bool,
}
impl Default for Port {
    fn default() -> Self {
        Self {
            peers: Default::default(),
            stats: Default::default(),
            command: None,
            due: NEVER,
            address_next: false,
            pointer_next: false,
            selected: false,
            request: false,
        }
    }
}
impl Port {
    pub fn attach(&mut self, address: u8, data: [u8; 256]) -> bool {
        if address > 127 || self.peers.contains_key(&address) {
            return false;
        }
        self.peers.insert(address, Device { data, pointer: 0 });
        true
    }
    pub fn contents(&self, address: u8) -> Option<&[u8; 256]> {
        self.peers.get(&address).map(|p| &p.data)
    }
    pub fn reset(&mut self) {
        *self = Self {
            peers: std::mem::take(&mut self.peers),
            stats: self.stats,
            ..Default::default()
        };
    }
    fn start_byte(&mut self, r: &mut Registers, i: usize, command: Byte, now: u64) {
        let b = base(i);
        let fd = r.read(b + 1, Width::Byte);
        let cycles = u64::from(DIVIDERS[(fd & 63) as usize]) << (fd >> 6);
        // [MODEL I2C-02] Nine bus pulses per byte. No clock stretching,
        // pad delays, bus contention or external master at present.
        self.command = Some(command);
        self.due = now.saturating_add(cycles * 9);
        self.request = false;
        r.set(b + 3, Width::Byte, r.read(b + 3, Width::Byte) & !TCF);
    }
    pub fn sync(&self, r: &Registers, irq: &mut Interrupts, i: usize) -> [bool; 2] {
        let b = base(i);
        let ctrl = r.read(b + 2, Width::Byte);
        let sr = r.read(b + 3, Width::Byte);
        if ctrl & (INTERRUPT | DISABLE) == INTERRUPT && sr & FLAG != 0 {
            irq.raise(VECTORS[i]);
        } else {
            irq.clear(VECTORS[i]);
        }
        let enabled = ctrl & (DMA_ENABLE | MASTER | DISABLE) == DMA_ENABLE | MASTER && self.request;
        [enabled && ctrl & TX != 0, enabled && ctrl & TX == 0]
    }
    pub fn write(&mut self, r: &mut Registers, i: usize, offset: u32, v: u32, now: u64) -> bool {
        let b = base(i);
        let old = r.read(b + 2, Width::Byte);
        match offset {
            0 => r.set(b, Width::Byte, v & 0xfe),
            1 if v & 0xc0 != 0xc0 => r.set(b + 1, Width::Byte, v),
            2 => {
                let mut status = r.read(b + 3, Width::Byte);
                if v & DISABLE != 0 {
                    self.reset();
                    status = TCF;
                } else if v & MASTER != 0 && (old & MASTER == 0 || v & RESTART != 0) {
                    self.stats.starts += 1;
                    self.address_next = true;
                    self.selected = false;
                    self.request = false;
                    status |= BUSY;
                } else if v & MASTER == 0 && old & MASTER != 0 {
                    self.stats.stops += 1;
                    self.selected = false;
                    self.request = false;
                    self.command = None;
                    self.due = NEVER;
                    status &= !BUSY;
                    if r.read(b + 5, Width::Byte) & 128 != 0 {
                        status |= FLAG;
                    }
                } else if v & RESTART != 0 {
                    status |= LOST | FLAG;
                }
                r.set(
                    b + 2,
                    Width::Byte,
                    if v & DISABLE != 0 {
                        DISABLE
                    } else {
                        v & !RESTART
                    },
                );
                r.set(b + 3, Width::Byte, status);
            }
            3 => r.set(
                b + 3,
                Width::Byte,
                r.read(b + 3, Width::Byte) & !(v & (LOST | FLAG)),
            ),
            4 => {
                if old & (DISABLE | TX | MASTER) == TX | MASTER {
                    let byte = if self.address_next {
                        self.address_next = false;
                        Byte::Address(v as u8)
                    } else {
                        Byte::Write(v as u8)
                    };
                    self.start_byte(r, i, byte, now);
                }
            }
            5 => r.set(b + 5, Width::Byte, v & 128),
            _ => return false,
        }
        true
    }
    pub fn receive(&mut self, r: &mut Registers, i: usize, now: u64) {
        if r.read(base(i) + 2, Width::Byte) & (MASTER | TX | DISABLE) == MASTER && self.due == NEVER
        {
            self.start_byte(r, i, Byte::Read, now);
        }
    }
    pub fn advance(&mut self, r: &mut Registers, i: usize) {
        let b = base(i);
        let Some(byte) = self.command.take() else {
            return;
        };
        self.due = NEVER;
        self.stats.bytes += 1;
        match byte {
            Byte::Address(v) => {
                self.stats.last_address = Some(v >> 1);
                self.selected = self.peers.contains_key(&(v >> 1));
                self.pointer_next = v & 1 == 0;
            }
            Byte::Write(v) => {
                if self.selected
                    && let Some(dev) = self.stats.last_address.and_then(|a| self.peers.get_mut(&a))
                {
                    if self.pointer_next {
                        dev.pointer = v;
                        self.pointer_next = false;
                    } else {
                        dev.data[dev.pointer as usize] = v;
                        dev.pointer = dev.pointer.wrapping_add(1);
                    }
                }
            }
            Byte::Read => {
                let mut value = 0xff;
                if self.selected
                    && let Some(dev) = self.stats.last_address.and_then(|a| self.peers.get_mut(&a))
                {
                    value = dev.data[dev.pointer as usize];
                    dev.pointer = dev.pointer.wrapping_add(1);
                }
                r.set(b + 4, Width::Byte, value.into());
            }
        }
        let mut status = (r.read(b + 3, Width::Byte) | TCF) & !NACK;
        if !self.selected {
            self.stats.nacks += 1;
            status |= NACK | FLAG;
        } else if r.read(b + 2, Width::Byte) & DMA_ENABLE != 0 {
            self.request = true;
        } else {
            status |= FLAG;
        }
        r.set(b + 3, Width::Byte, status);
    }
}
