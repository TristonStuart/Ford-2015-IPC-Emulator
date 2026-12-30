//! FR33 board wiring. All inputs are explicit, including unknown register handling.
pub mod eeprom;
mod outputs;
pub use outputs::{Indicators, LAMPS};
mod memory_map;
use e200::{Access, Bus, BusFault, FaultKind, Width};
use eeprom::Eeprom;
use images::{Encoding, ImageSet, Slot};
use memory_map::Memory;
use mpc5606s::{Coverage, Peripherals, Transfer};

#[derive(Clone)]
pub struct Board {
    pub(crate) mem: Memory,
    pub(crate) mcu: Peripherals,
    pub(crate) chip: Eeprom,
    pub(crate) now: u64,
    next: u64,
    dma_busy: bool,
    pub(crate) data_reads: u64,
}
impl Board {
    pub(crate) fn new(input: &ImageSet, coverage: Coverage, profile: crate::ClockConfig) -> Self {
        let mut b = Self {
            mem: Memory::new(input),
            mcu: Peripherals::with_clocks(coverage, profile),
            chip: Eeprom::new(
                input
                    .get(Slot::Eeprom(Encoding::Physical))
                    .map(|b| b.try_into().unwrap()),
            ),
            now: 0,
            next: u64::MAX,
            dma_busy: false,
            data_reads: 0,
        };
        b.initialize_pins();
        // [ASSUMPTION PIN-01] Nominal parked analog inputs in 10-bit
        // codes. ADC0 samples these only when the guest requests it.
        for channel in (32..=41).chain(43..=48) {
            let level = match channel {
                36 => 600,
                37 => 400,
                40 => 658,
                33 | 34 => 300,
                _ => 512,
            };
            b.mcu.drive_analog(channel, level);
        }
        b
    }
    fn initialize_pins(&mut self) {
        // [ASSUMPTION PIN-01] Idle switches and a populated display power rail.
        for pin in [0x7d, 0x7e, 0x7f, 0x7a, 0x69, 0x47, 0x2c] {
            self.mcu.drive_pin(pin, true)
        }
    }
    pub fn peek(&self, address: u32, width: Width) -> Option<u32> {
        self.mem
            .peek(address, width)
            .or_else(|| self.mcu.peek_at(address, width, self.now))
    }
    pub fn cycles(&self) -> u64 {
        self.now
    }
    pub fn peripherals(&self) -> &Peripherals {
        &self.mcu
    }
    pub fn eeprom(&self) -> &Eeprom {
        &self.chip
    }
    pub fn set_analog_input(&mut self, channel: u8, value: u16) -> bool {
        self.mcu.drive_analog(channel, value)
    }
    pub fn set_input_pin(&mut self, pin: u8, high: bool) {
        self.mcu.drive_pin(pin, high)
    }
    pub(crate) fn reset(&mut self, cause: crate::ResetCause) {
        self.mem.reset_ram();
        let was_selected = self.mcu.output_pin(0x1c);
        self.mcu.reset_at(cause, self.now);
        if was_selected {
            self.mcu.drive_analog(37, 400);
        }
        self.chip.select(false, self.now);
        self.chip.clock(false, false, self.now);
        self.initialize_pins();
        self.schedule();
    }
    pub(crate) fn schedule(&mut self) {
        self.next = self
            .mcu
            .deadline()
            .min(self.chip.busy_until().unwrap_or(u64::MAX))
    }
    pub(crate) fn tick(&mut self, cycles: u32) -> Option<mpc5606s::Tick> {
        self.now += self.mcu.ticks_for_cpu(cycles);
        if self.now < self.next {
            return None;
        }
        if self.chip.busy_until().is_some_and(|end| self.now >= end) {
            self.chip.advance(self.now);
            self.mcu.drive_pin(0x2c, self.chip.data_out());
        }
        let tick = self.mcu.advance(self.now);
        self.schedule();
        Some(tick)
    }
    // Sample pin levels after any SIUL write. Parallel port writes and pin
    // mux changes must reach exactly the same chip as individual byte writes.
    fn serial(&mut self) {
        self.chip.select(self.mcu.output_pin(0x29), self.now);
        self.chip.clock(
            self.mcu.output_pin(0x2a),
            self.mcu.output_pin(0x2b),
            self.now,
        );
        self.mcu.drive_pin(0x2c, self.chip.data_out());
    }
    fn transfer(&mut self, mut t: Transfer) -> Result<(), BusFault> {
        // [MODEL DMA-02] Instantaneous transfer. Preserve order, strides and
        // completion IRQ. Interleaving of DMA and instruction fetches is pending.
        for _ in 0..t.repeat {
            if t.source_width == t.dest_width && t.source_width <= 4 {
                let w = match t.source_width {
                    1 => Width::Byte,
                    2 => Width::Half,
                    _ => Width::Word,
                };
                for _ in 0..t.count / t.source_width {
                    let v = self.read(t.source, w)?;
                    self.write(t.destination, w, v)?;
                    t.source = t.source.wrapping_add_signed(t.source_stride);
                    t.destination = t.destination.wrapping_add_signed(t.dest_stride);
                }
            } else {
                for j in 0..t.count {
                    let v = self.read(t.source.wrapping_add(j % t.source_width), Width::Byte)?;
                    self.write(t.destination.wrapping_add(j % t.dest_width), Width::Byte, v)?;
                    if j % t.source_width == t.source_width - 1 {
                        t.source = t.source.wrapping_add_signed(t.source_stride)
                    }
                    if j % t.dest_width == t.dest_width - 1 {
                        t.destination = t.destination.wrapping_add_signed(t.dest_stride)
                    }
                }
            }
            t.source = t.source.wrapping_add_signed(t.source_adjust);
            t.destination = t.destination.wrapping_add_signed(t.dest_adjust);
        }
        self.mcu.finish_dma(&t);
        Ok(())
    }
}
impl Bus for Board {
    fn fetch16(&self, a: u32) -> Result<u16, BusFault> {
        self.mem.fetch(a)
    }
    fn read(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        if Peripherals::mapped(a) {
            return self.mcu.read(a, w, self.now);
        }
        if a == 0x87fffffc {
            return Ok(0x02000000u32 >> (32 - 8 * w as u32));
        }
        if (0x00800000..0x00810000).contains(&a) {
            self.data_reads += 1
        }
        self.mem.peek(a, w).ok_or(BusFault {
            address: a,
            width: w,
            access: Access::Read,
            kind: FaultKind::Unmapped,
        })
    }
    fn write(&mut self, a: u32, w: Width, v: u32) -> Result<(), BusFault> {
        if !Peripherals::mapped(a) {
            return self.mem.store(a, w, v);
        }
        let siul = (0xc3f90000..0xc3f91000).contains(&a);
        let selected = siul && self.mcu.output_pin(0x1c);
        let dma = self.mcu.write(a, w, v, self.now)?;
        if siul {
            // [ASSUMPTION PIN-01] Channel 37 changes with the selector pin.
            if self.mcu.output_pin(0x1c) != selected {
                self.mcu.drive_analog(37, if selected { 400 } else { 100 });
            }
            self.serial()
        }
        if let Some(t) = dma {
            if self.dma_busy {
                return Err(BusFault {
                    address: a,
                    width: w,
                    access: Access::Write,
                    kind: FaultKind::UnsupportedDma,
                });
            }
            self.dma_busy = true;
            let result = self.transfer(t);
            self.dma_busy = false;
            result?;
        }
        self.schedule();
        Ok(())
    }
}

impl display::Scanout for Board {
    fn register(&self, offset: u32) -> u32 {
        if offset >= 0x4000 {
            return 0;
        }
        self.mcu.peek(0xffe7c000 + offset, Width::Word).unwrap_or(0)
    }
    fn pixels(&self, address: u32) -> Option<&[u8]> {
        self.mem.region(address)
    }
}
