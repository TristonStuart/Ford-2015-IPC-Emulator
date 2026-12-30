//! FR33 board wiring. All inputs are explicit, including unknown register handling.
#[cfg(test)]
mod deadlines;
pub mod eeprom;
mod lighting;
pub use lighting::{FaceLight, Lighting};
mod outputs;
pub use outputs::{Indicators, LAMPS};
mod memory_map;
#[cfg(test)]
mod reads;
use e200::{Access, Bus, BusFault, FaultKind, Width};
use eeprom::Eeprom;
use images::{BOOT_WINDOW_BASE, Encoding, ImageSet, Slot};
use memory_map::Memory;
use mpc5606s::{Beat, Coverage, FlashBank, GraphicsMaster, Peripherals};

#[derive(Clone)]
pub struct Board {
    pub(crate) mem: Memory,
    pub(crate) mcu: Peripherals,
    pub(crate) chip: Eeprom,
    pub(crate) now: u64,
    next: u64,
    data_reads: u64,
    graphics_reads: u64,
    pub(crate) timed_graphics: bool,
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
            data_reads: 0,
            graphics_reads: 0,
            timed_graphics: false,
        };
        assert!(b.mcu.initialize_code_flash(Memory::initial_program(input)));
        assert!(b.mcu.attach_graphics(Memory::graphics(input)));
        if let Some(bytes) = input.get(Slot::DataFlash) {
            b.mcu
                .initialize_data_flash(bytes.try_into().expect("validated data flash length"));
        }
        // [ASSUMPTION PIN-02] PB10 is a CAN1 receive option and the
        // code configures its falling edge. No PCB confirmation. Leave
        // CAN0 wake disconnected. PB1 is a lamp output on this board.
        b.mcu.set_can_wake_pad(can::Channel::Can1, Some(26));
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
    fn graphics_bytes(&self, a: u32) -> Option<&[u8]> {
        self.mcu
            .graphics_device()
            .committed()
            .get((a - 0x8000_0000) as usize..)
    }
    pub fn peek(&self, address: u32, width: Width) -> Option<u32> {
        if (0x8000_0000..=0x80ff_ffff).contains(&address) {
            return Memory::value(self.graphics_bytes(address)?, width);
        }
        if address >= BOOT_WINDOW_BASE {
            return self.mem.peek(address, width);
        }
        self.mem
            .peek(address, width)
            .or_else(|| self.mcu.serial_window(address, width))
            .or_else(|| self.mcu.peek_at(address, width, self.now))
    }
    /// Successful CPU and eDMA data accesses. Fetches, debugger
    /// peeks, direct DCU scanout and QuadSPI commands are separate.
    pub fn data_flash_reads(&self) -> u64 {
        self.data_reads
    }
    pub fn graphics_reads(&self) -> u64 {
        self.graphics_reads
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
        self.mcu.drive_pin_at(pin, high, self.now);
        self.schedule()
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
        if cause != crate::ResetCause::StandbyWake {
            self.initialize_pins();
        }
        self.schedule();
    }
    pub(crate) fn schedule(&mut self) {
        self.next = self
            .mcu
            .deadline()
            .min(self.chip.busy_until().unwrap_or(u64::MAX))
    }
    #[inline(always)]
    pub(crate) fn tick(&mut self, cycles: u32) -> Result<Option<mpc5606s::Tick>, BusFault> {
        self.now += self.mcu.ticks_for_cpu(cycles);
        if self.now < self.next {
            return Ok(None);
        }
        self.service_devices().map(Some)
    }
    /// No instruction can retire while asleep or waiting on a device.
    pub(crate) fn idle_until(&mut self, end: u64) -> Result<Option<mpc5606s::Tick>, BusFault> {
        if !self.mcu.in_standby() || !self.mcu.wakeup_requested() {
            if end.min(self.next) == u64::MAX {
                return Ok(None);
            }
            self.now = self.now.max(end.min(self.next));
            if self.now < self.next {
                return Ok(None);
            }
        }
        self.service_devices().map(Some)
    }
    #[inline(never)]
    fn service_devices(&mut self) -> Result<mpc5606s::Tick, BusFault> {
        if self.chip.busy_until().is_some_and(|end| self.now >= end) {
            self.chip.advance(self.now);
            self.mcu.drive_pin_at(0x2c, self.chip.data_out(), self.now);
        }
        let tick = self.mcu.advance(self.now);
        if self.mcu.in_standby() {
            // CS and CLK are no longer driven. An already started
            // Microwire program cycle is an independent device event.
            self.serial();
            self.schedule();
            return Ok(tick);
        }
        // [MODEL DMA-04] Settle due beats on the instruction boundary.
        // A single master serializes memory traffic without CPU wait states.
        while let Some(beat) = self.mcu.poll_dma(self.now) {
            let result = match beat {
                Beat::Read { address, width } if (0x8000_0000..=0x80ff_ffff).contains(&address) => {
                    self.graphics(GraphicsMaster::Dma, address, width)
                }
                Beat::Read { address, width } => {
                    match self.mcu.serial_dma_window(address, width, self.now) {
                        Some(v) => Ok(v),
                        None => self.read(address, width),
                    }
                }
                Beat::Write {
                    address,
                    width,
                    value,
                } => self.write(address, width, value).map(|_| 0),
            };
            self.mcu.complete_dma(result)?;
        }
        self.schedule();
        Ok(tick)
    }
    /// [MODEL QSPI-01] Fixed and core-only policies use direct
    /// graphics reads. Board timing uses the serial controller.
    fn graphics(&mut self, master: GraphicsMaster, a: u32, w: Width) -> Result<u32, BusFault> {
        if self.timed_graphics {
            let result = self.mcu.request_graphics(master, a, w, self.now);
            self.schedule();
            result?;
        }
        self.mcu.observe_graphics_read();
        let value = self
            .graphics_bytes(a)
            .and_then(|bytes| Memory::value(bytes, w))
            .ok_or(BusFault {
                address: a,
                width: w,
                access: Access::Read,
                kind: FaultKind::Unmapped,
            })?;
        self.graphics_reads += 1;
        Ok(value)
    }
    #[inline(never)]
    fn fetch_while_modifying(&mut self, a: u32) -> Result<u16, BusFault> {
        let result = self.mcu.fetch_flash(a, self.now);
        self.schedule();
        result
    }
    #[inline(never)]
    fn read_device(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        if a >= BOOT_WINDOW_BASE {
            return self.mem.peek(a, w).ok_or(BusFault {
                address: a,
                width: w,
                access: Access::Read,
                kind: FaultKind::MissingImage,
            });
        }
        if Peripherals::mapped(a) || FlashBank::for_address(a).is_some() {
            let read = self.mcu.read_scheduled(a, w, self.now);
            if Peripherals::data_flash_address(a) && read.value.is_ok() {
                self.data_reads += 1;
            }
            if read.refresh_deadline {
                self.schedule();
            }
            return read.value;
        }
        if let Some(value) = self.mcu.serial_window(a, w) {
            return Ok(value);
        }
        if (0x8000_0000..=0x80ff_ffff).contains(&a) {
            return self.graphics(GraphicsMaster::Cpu, a, w);
        }
        self.mem.peek(a, w).ok_or(BusFault {
            address: a,
            width: w,
            access: Access::Read,
            kind: FaultKind::Unmapped,
        })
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
        self.mcu.drive_pin_at(0x2c, self.chip.data_out(), self.now);
    }
}
impl Bus for Board {
    #[inline(always)]
    fn fetch16(&mut self, a: u32) -> Result<u16, BusFault> {
        if self.mcu.modifying_bank().is_some() && a & 1 == 0 && a < images::PROGRAM_SIZE as u32 {
            return self.fetch_while_modifying(a);
        }
        self.mem.fetch(a, self.mcu.code_flash())
    }
    // Keep common checked memory reads inside the instruction loop.
    // The controller owns accesses to busy or suspended flash. The
    // existing timing model still sees and charges the original address.
    #[inline(always)]
    fn read(&mut self, a: u32, w: Width) -> Result<u32, BusFault> {
        let bytes = if a < images::PROGRAM_SIZE as u32 && self.mcu.modifying_bank().is_none() {
            &self.mcu.code_flash()[a as usize..]
        } else if let Some(ram) = self.mem.main_ram(a) {
            ram
        } else {
            return self.read_device(a, w);
        };
        Memory::value(bytes, w).ok_or(BusFault {
            address: a,
            width: w,
            access: Access::Read,
            kind: FaultKind::Unmapped,
        })
    }
    fn write(&mut self, a: u32, w: Width, v: u32) -> Result<(), BusFault> {
        if a >= BOOT_WINDOW_BASE || !(Peripherals::mapped(a) || FlashBank::for_address(a).is_some())
        {
            if (0x8000_0000..=0x87ff_ffff).contains(&a)
                && let Some(response) = self.mcu.graphics_write_error(a, w, self.now)
            {
                return response;
            }
            return self.mem.store(a, w, v);
        }
        let siul = (0xc3f90000..0xc3f91000).contains(&a);
        let selected = siul && self.mcu.output_pin(0x1c);
        self.mcu.write(a, w, v, self.now)?;
        if siul {
            // [ASSUMPTION PIN-01] Channel 37 changes with the selector pin.
            if self.mcu.output_pin(0x1c) != selected {
                self.mcu.drive_analog(37, if selected { 400 } else { 100 });
            }
            self.serial()
        }
        self.schedule();
        Ok(())
    }
}

impl display::Scanout for Board {
    fn register(&self, offset: u32) -> u32 {
        self.mcu.scan_register(offset)
    }
    fn invalid_layers(&self) -> u16 {
        self.mcu.scan_invalid_layers()
    }
    fn cursor_visible(&self) -> bool {
        self.mcu.scan_cursor_visible()
    }
    fn pixels(&self, address: u32) -> Option<&[u8]> {
        if address < images::PROGRAM_SIZE as u32 {
            return self.mcu.code_flash().get(address as usize..);
        }
        if (0x00800000..=0x0080ffff).contains(&address) {
            return self.mcu.data_flash().get((address - 0x00800000) as usize..);
        }
        if (0x8000_0000..=0x80ff_ffff).contains(&address) {
            return self.graphics_bytes(address);
        }
        self.mem.region(address)
    }
}
