//! Serial flash controller. The status and command FIFO are distinct from
//! ordinary graphics reads through the AHB window. PXD10RM chapter 30.
pub(super) mod ahb;
mod rx;
mod transfer;
mod tx;
use crate::{
    REFERENCE_HZ,
    clocks::{ClockConfig, PLL1},
    interrupts::Interrupts,
    registers::{CGM, Registers},
};
use e200::Width;
use std::sync::Arc;
use transfer::Transfer;
pub(super) const BASE: u32 = 0xfffa8000;
pub const RX_WINDOW: u32 = 0x87ff_fffc;
const RBSR: u32 = BASE + 0x10c;
const RBDR: u32 = BASE + 0x110;
const STATUS: u32 = BASE + 0x15c;
const FLAGS: u32 = BASE + 0x160;
const ENABLE: u32 = BASE + 0x164;
const BUSY: u32 = 3;
const RXNE: u32 = 1 << 16;
const COMPLETE: u32 = 1;
const OVERFLOW: u32 = 1 << 17;
const DRAIN_DMA: u32 = 1 << 21;
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Statistics {
    pub commands: u64,
    pub completed: u64,
    pub received: u64,
    pub drained: u64,
    pub dma_drained: u64,
    pub overflows: u64,
    pub underruns: u64,
    pub tx_buffered: u8,
    pub rejected_tx_words: u64,
    pub busy_reads: u64,
    pub interrupted: u64,
    pub last_opcode: Option<u8>,
    pub pending: u16,
    pub buffered: u8,
}

const NEVER: u64 = u64::MAX;

#[derive(Clone)]
pub(super) struct Flash {
    pub(super) device: serial_nor::Device,
    tx: tx::Buffer,
    outgoing: Option<tx::Send>,
    pub due: u64,
    transfer: Option<Transfer>,
    rx: rx::Buffer,
    pub(super) ahb: ahb::Aperture,
    stats: Statistics,
    status2: u8,
}
impl Default for Flash {
    fn default() -> Self {
        // [ASSUMPTION QSPI-02] Provisional second status byte with QE set.
        // It is visible only after a serial status command completes.
        Self {
            device: serial_nor::Device::blank(serial_nor::Timing::nominal(REFERENCE_HZ)),
            tx: Default::default(),
            outgoing: None,
            due: NEVER,
            transfer: None,
            rx: Default::default(),
            ahb: Default::default(),
            stats: Default::default(),
            status2: 2,
        }
    }
}
pub(super) fn handles(a: u32, w: Width) -> bool {
    a >= BASE && w == Width::Word && a & 3 == 0 && matches!(a-BASE,0x100..=0x148|0x150..=0x164)
}
pub(super) fn initialize(r: &mut Registers) {
    r.put(BASE + 0x158, 0x403);
    r.put(FLAGS, 1 << 27);
}
pub(super) fn active(r: &Registers) -> bool {
    r.word(BASE) & 0x4080 == 128
}
fn source(r: &Registers, profile: ClockConfig, sys: u32) -> u32 {
    let pll = if r.word(PLL1) & 8 == 0 {
        0
    } else {
        profile.pll_hz(r, PLL1).unwrap_or(0)
    };
    match r.word(CGM + 0x398) >> 24 {
        0 => sys,
        1 => sys / 2,
        2 => pll,
        3 => pll / 2,
        _ => 0,
    }
}
impl Flash {
    pub fn attach(&mut self, bytes: Arc<[u8]>) -> bool {
        if self.transfer.is_some() || self.outgoing.is_some() || self.ahb.active() {
            return false;
        }
        self.device.attach(bytes)
    }
    pub fn stats(&self) -> Statistics {
        Statistics {
            pending: self.transfer.map_or_else(
                || self.outgoing.as_ref().map_or(0, |s| s.remaining),
                |t| t.remaining,
            ),
            tx_buffered: self.tx.bytes(),
            buffered: self.rx.len(),
            ..self.stats
        }
    }
    pub fn reset(&mut self) {
        if self.transfer.is_some() || self.outgoing.is_some() {
            self.stats.interrupted += 1
        }
        self.ahb.invalidate();
        *self = Self {
            device: self.device.clone(),
            ahb: std::mem::take(&mut self.ahb),
            stats: self.stats,
            status2: self.status2,
            ..Self::default()
        };
    }
    pub fn sync(r: &Registers, irq: &mut Interrupts) -> bool {
        let enabled = if active(r) {
            r.word(FLAGS) & r.word(ENABLE)
        } else {
            0
        };
        for (v, mask) in [
            (201, 0x04020200),
            (202, 0),
            (203, 1 << 27),
            (204, 1),
            (205, 1 << 16),
            (206, 0xe0),
        ] {
            if enabled & mask != 0 {
                irq.raise(v)
            } else {
                irq.clear(v)
            }
        }
        active(r) && r.word(ENABLE) & DRAIN_DMA != 0 && r.word(STATUS) & RXNE != 0
    }
    pub fn graphics_activity(&self) -> ahb::Activity {
        self.ahb.stats()
    }
    pub fn mapped_held(&self, master: ahb::Master) -> bool {
        self.transfer.is_some() || self.outgoing.is_some() || self.ahb.held(master)
    }
    pub fn request(
        &mut self,
        r: &mut Registers,
        master: ahb::Master,
        address: u32,
        now: u64,
        profile: ClockConfig,
        sys: u32,
    ) -> Result<(), e200::FaultKind> {
        if !active(r) || r.word(BASE) & 0x78 != 8 {
            return Err(e200::FaultKind::UnsupportedRegister);
        }
        if self.transfer.is_some() || self.outgoing.is_some() {
            // An in-flight register command owns the serial clock.
            return Err(e200::FaultKind::WaitState);
        }
        let hz = source(r, profile, sys);
        if hz == 0 {
            return Err(e200::FaultKind::UnsupportedRegister);
        }
        let result = self
            .ahb
            .read(r, master, address, now, hz, self.status2 & 2 != 0);
        self.due = self.ahb.due();
        result
    }
    pub fn window(&self, r: &Registers, a: u32, w: Width) -> Option<u32> {
        self.rx.window(r, a, w)
    }
    /// The eDMA master receives a word at ARDB and advances its
    /// circular read pointer. CPU loads leave it for a flag write.
    pub fn dma_read(&mut self, r: &mut Registers, a: u32, w: Width) -> Option<u32> {
        if a != RX_WINDOW || w != Width::Word || !active(r) || r.word(ENABLE) & DRAIN_DMA == 0 {
            return None;
        }
        let value = self.rx.window(r, a, w)?;
        if self.rx.pop(r) {
            self.stats.dma_drained += 1;
        }
        Some(value)
    }
    pub fn read(&self, r: &Registers, a: u32) -> u32 {
        if a == BASE + 0x154 || a == FLAGS && !active(r) {
            0
        } else {
            r.word(a)
        }
    }
    pub fn configure(&mut self, r: &mut Registers, v: u32) {
        if v & 0x800 != 0 || !active(r) {
            self.tx.clear(r)
        }
        if v & 0x400 != 0 || !active(r) {
            self.rx.clear(r)
        }
        if !active(r) {
            self.ahb.reset(r);
            if self.transfer.take().is_some() || self.outgoing.take().is_some() {
                self.stats.interrupted += 1
            }
            self.due = NEVER;
            r.put(STATUS, 0)
        }
    }
    pub fn write(
        &mut self,
        r: &mut Registers,
        a: u32,
        v: u32,
        now: u64,
        profile: ClockConfig,
        sys: u32,
    ) -> bool {
        match a - BASE {
            0x100 => {
                if r.word(STATUS) & 2 != 0 {
                    r.put(FLAGS, r.word(FLAGS) | 0x40)
                } else {
                    r.put(a, v)
                }
            }
            0x104 => {
                if !active(r) {
                    return true;
                }
                if self.ahb.active() {
                    r.put(FLAGS, r.word(FLAGS) | 0x80);
                    return true;
                }
                if r.word(STATUS) & BUSY != 0 {
                    r.put(FLAGS, r.word(FLAGS) | 0x40);
                    return true;
                }
                // [UNIMPLEMENTED QSPI-03] Other devices and operations
                // are host model gaps. Do not invent a part ID or
                // acknowledge an unsupported chip operation.
                if r.word(BASE) & 0x78 != 8 {
                    return false;
                }
                let address = r.word(BASE + 0x100);
                let quad = self.status2 & 2 != 0;
                let hz = source(r, profile, sys);
                if let Some(transfer) =
                    Transfer::read(v, address, quad, now, hz, r.word(BASE + 0x108) & 1 != 0)
                {
                    self.due = transfer.due();
                    self.transfer = Some(transfer);
                } else if let Some(cmd) =
                    tx::Send::new(v, address, quad, now, hz, self.device.deadline().is_some())
                {
                    self.due = cmd.due();
                    self.outgoing = Some(cmd);
                } else {
                    return false;
                }
                r.put(a, v);
                r.put(STATUS, r.word(STATUS) | BUSY);
                self.stats.commands += 1;
                self.stats.last_opcode = Some(v as u8);
            }
            0x108 => {
                if r.word(BASE) & 0x4000 != 0 {
                    r.put(a, v & 0x67)
                }
            }
            0x10c..=0x150 | 0x15c => {} // read-only
            0x154 => {
                if active(r) && !self.tx.push(r, v) {
                    self.stats.rejected_tx_words += 1
                }
            }
            0x158 => r.put(a, v & 0x00fffcff),
            0x160 => {
                if active(r) {
                    r.put(a, r.word(a) & !(v & 0x0c0302e1));
                    self.tx.update(r);
                    if v & RXNE != 0 && self.rx.pop(r) {
                        self.stats.drained += 1;
                    }
                }
            }
            0x164 => r.put(a, v & 0x0c2302e1),
            _ => return false,
        }
        true
    }
    fn receive(&self, t: Transfer) -> u32 {
        let mut data = [0; 4];
        for (i, byte) in data.iter_mut().take(t.count().into()).enumerate() {
            *byte = match t.opcode {
                0x35 => self.status2,
                0x05 => self.device.status(),
                _ => self.device.committed()[(t.address as usize + i) & 0xff_ffff],
            };
        }
        u32::from_be_bytes(data)
    }
    pub fn chip_due(&self) -> u64 {
        self.device.deadline().unwrap_or(NEVER)
    }
    /// [ASSUMPTION NOR-04] Reads overlapping a self-timed pulse see
    /// committed bytes. Clear the AHB line when those bytes change.
    pub fn chip_tick(&mut self, r: &mut Registers, now: u64) {
        if self.device.advance(now) && !self.ahb.active() {
            self.ahb.reset(r)
        }
    }
    pub fn count_busy_read(&mut self) {
        if self.device.deadline().is_some() {
            self.stats.busy_reads += 1
        }
    }
    pub fn advance(&mut self, r: &mut Registers, now: u64, gate: crate::gates::Line) {
        if self.ahb.active() {
            self.ahb.advance(r, now);
            self.due = self.ahb.due();
            return;
        }
        while self.due <= now && self.due != NEVER {
            let at = gate.due(self.due);
            self.chip_tick(r, at);
            if let Some(cmd) = &mut self.outgoing {
                match cmd.edge(r, &mut self.tx, &mut self.device, at) {
                    tx::Result::More => {
                        self.due = cmd.due();
                        continue;
                    }
                    tx::Result::Starved => self.stats.underruns += 1,
                    tx::Result::Finished => self.stats.completed += 1,
                }
                self.outgoing = None;
                self.due = NEVER;
                r.put(STATUS, r.word(STATUS) & !BUSY);
                r.put(FLAGS, r.word(FLAGS) | COMPLETE);
                continue;
            }
            let mut t = self.transfer.take().expect("scheduled serial operation");
            if !matches!(t.opcode, 0x05 | 0x35) {
                self.count_busy_read()
            }
            let n = t.count();
            if self.rx.push(r, self.receive(t), n) {
                self.stats.received += u64::from(n);
                t.advance(n);
                if t.remaining != 0 {
                    self.due = t.due();
                    self.transfer = Some(t);
                    continue;
                }
                self.stats.completed += 1;
            } else {
                // A full buffer stops the current read. Unread entries
                // remain visible and TFF accompanies the sticky RBOF.
                self.stats.overflows += 1;
                r.put(FLAGS, r.word(FLAGS) | OVERFLOW);
            }
            self.due = NEVER;
            r.put(STATUS, r.word(STATUS) & !BUSY);
            r.put(FLAGS, r.word(FLAGS) | COMPLETE);
        }
    }
}
