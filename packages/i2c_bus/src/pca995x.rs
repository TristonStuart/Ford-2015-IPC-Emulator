//! PCA9952 / PCA9955 (16 outputs). NXP PCA9952_PCA9955, revision 7.3,
//! sections 7.1–7.7. Nominal current ratios only. No PCB-specific routes.
use crate::Device;
const PWM: usize = 0x0a;
const GAIN: usize = 0x22;
const GROUP: usize = 8;
const FREQ: usize = 9;
const OFFSET: usize = 0x3a;
const SUB: usize = 0x3b;
const ALL: usize = 0x3e;
const PWM_ALL: usize = 0x42;
const CURRENT_ALL: usize = 0x43;
const MODE2_ACK: u8 = 8;
const MODE2_BLINK: u8 = 0x20;
const SLEEP: u8 = 0x10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    Control,
    Data,
    General,
    Reset,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    On,
    Individual,
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub mode: Mode,
    pub pwm: u8,
    pub gain: u8,
    /// Average drive over a PWM cycle, scaled to 0…65535, including
    /// the current gain. A programmed blink gates that average.
    pub drive: u16,
}

#[derive(Clone)]
pub struct Driver {
    registers: [u8; 68],
    active: [u8; 68],
    input: Input,
    pointer: u8,
    increment: bool,
    dirty: bool,
    enabled: bool,
}
impl Default for Driver {
    fn default() -> Self {
        let mut registers = [0; 68];
        registers[0] = 9;
        registers[1] = 5;
        registers[GROUP] = 255;
        registers[OFFSET] = 8;
        registers[SUB..ALL].fill(0xec);
        registers[ALL] = 0xe0;
        Self {
            registers,
            active: registers,
            input: Input::Control,
            pointer: 0,
            increment: false,
            dirty: false,
            enabled: true,
        }
    }
}
impl Driver {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled
    }
    pub fn register(&self, address: u8) -> Option<u8> {
        match address as usize {
            0 => Some(self.registers[0] | u8::from(self.increment) << 7),
            1..=0x41 => Some(self.registers[address as usize]),
            _ => None,
        }
    }
    pub fn group_duty(&self) -> u8 {
        self.active[GROUP]
    }
    pub fn sleeping(&self) -> bool {
        self.active[0] & SLEEP != 0
    }
    pub fn output(&self, index: usize, tick: u64, reference_hz: u64) -> Option<Output> {
        if index >= 16 || reference_hz == 0 {
            return None;
        }
        let a = &self.active;
        let mode = match a[2 + index / 4] >> (2 * (index % 4)) & 3 {
            0 => Mode::Off,
            1 => Mode::On,
            2 => Mode::Individual,
            _ => Mode::Group,
        };
        let pwm = a[PWM + index];
        let gain = a[GAIN + index];
        // [MODEL LED-01] Average the fast carriers. Blink uses nominal
        // 8 MHz oscillator cycles from the board reference timeline.
        let envelope = match mode {
            Mode::Off => 0,
            Mode::On => 65536,
            Mode::Individual => u32::from(pwm) * 256,
            Mode::Group if a[1] & MODE2_BLINK == 0 => u32::from(pwm) * u32::from(a[GROUP]),
            Mode::Group => {
                let cycles = u128::from(tick) * 8_000_000 / u128::from(reference_hz);
                let phase = (cycles / (2048 * (u128::from(a[FREQ]) + 1))) & 255;
                if phase < u128::from(a[GROUP]) {
                    u32::from(pwm) * 256
                } else {
                    0
                }
            }
        };
        let drive = if !self.enabled || self.sleeping() {
            0
        } else {
            ((envelope * u32::from(gain) + 127) / 255).min(65535) as u16
        };
        Some(Output {
            mode,
            pwm,
            gain,
            drive,
        })
    }
    fn next(&mut self) {
        if !self.increment {
            return;
        }
        let (first, last) = match self.registers[0] >> 5 & 3 {
            0 => (0, 0x41),
            1 => (0x0a, 0x19),
            2 => (0, 0x31),
            _ => (8, 0x19),
        };
        self.pointer = if self.pointer == last {
            first
        } else {
            self.pointer.wrapping_add(1) & 127
        };
    }
    fn latch(&mut self) {
        if self.dirty {
            self.active = self.registers;
            self.dirty = false;
        }
    }
    fn put(&mut self, value: u8) {
        let addr = self.pointer as usize;
        // [MODEL LED-02] Assume healthy loads and a stable supply.
        // Tests complete without a fault. Reserved locations read zero.
        let r = &mut self.registers;
        match addr {
            0 => r[0] = value & 0x7f,
            1 => r[1] = 5 | (value & 0x28),
            2..=5 | 8..=0x19 | 0x22..=0x31 => r[addr] = value,
            OFFSET => r[addr] = value & 15,
            SUB..=ALL => r[addr] = value & 0xfe,
            PWM_ALL => r[PWM..PWM + 16].fill(value),
            CURRENT_ALL => r[GAIN..GAIN + 16].fill(value),
            _ => return,
        }
        self.dirty = true;
        if self.registers[1] & MODE2_ACK != 0 {
            self.latch()
        }
    }
}
impl Device for Driver {
    fn accepts(&self, primary: u8, address: u8, read: bool) -> bool {
        if address == 0 {
            return !read;
        }
        if primary == address {
            return true;
        }
        !read
            && (0..4).any(|i| {
                self.registers[0] & (8 >> i) != 0 && self.registers[SUB + i] >> 1 == address
            })
    }
    fn begin(&mut self, address: u8, read: bool) {
        self.input = if address == 0 {
            Input::General
        } else if read {
            Input::Data
        } else {
            Input::Control
        }
    }
    fn write(&mut self, value: u8) -> bool {
        match self.input {
            Input::Control => {
                self.pointer = value & 127;
                self.increment = value & 128 != 0;
                self.input = Input::Data;
            }
            Input::Data => {
                self.put(value);
                self.next();
            }
            Input::General if value == 6 => self.input = Input::Reset,
            _ => {
                self.input = Input::Invalid;
                return false;
            }
        }
        true
    }
    fn read(&mut self) -> u8 {
        let value = self.register(self.pointer).unwrap_or(0);
        self.next();
        value
    }
    fn restart(&mut self) {
        self.input = Input::Control
    }
    fn stop(&mut self) {
        if self.input == Input::Reset {
            let enabled = self.enabled;
            *self = Self::default();
            self.enabled = enabled;
        } else {
            self.latch()
        }
        self.input = Input::Control;
    }
    fn abort(&mut self) {
        self.input = Input::Control;
        if self.dirty {
            self.registers = self.active;
            self.dirty = false;
        }
    }
}
