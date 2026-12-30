//! Seven-bit, byte-level I²C bus. The caller owns SCL, START and STOP
//! timing. The bus owns devices and their state across checkpoints.
use std::{any::Any, collections::BTreeMap};

mod register_file;
pub use register_file::RegisterFile;
pub mod pca995x;

/// Implement this trait and Clone to attach a new peripheral. There is
/// no knowledge of a particular board, CPU or target program here.
pub trait Device: Any + Send + Sync {
    /// A device can respond to a shared group address in addition
    /// to its individual physical address.
    fn accepts(&self, primary: u8, address: u8, _read: bool) -> bool {
        primary == address
    }
    fn begin(&mut self, address: u8, read: bool);
    fn write(&mut self, data: u8) -> bool;
    fn read(&mut self) -> u8;
    fn restart(&mut self) {}
    fn stop(&mut self) {}
    /// A controller reset during a transaction is not a STOP.
    fn abort(&mut self) {}
}

trait Attached: Device {
    fn copy(&self) -> Box<dyn Attached>;
}
impl<T: Device + Clone> Attached for T {
    fn copy(&self) -> Box<dyn Attached> {
        Box::new(self.clone())
    }
}
impl Clone for Box<dyn Attached> {
    fn clone(&self) -> Self {
        self.as_ref().copy()
    }
}

#[derive(Clone, Default)]
pub struct Bus {
    peers: BTreeMap<u8, Box<dyn Attached>>,
    selected: Vec<u8>,
    active: bool,
    reading: bool,
}
impl Bus {
    pub fn occupied(&self, primary: u8) -> bool {
        self.peers.contains_key(&primary)
    }
    pub fn attach<D: Device + Clone>(&mut self, primary: u8, device: D) -> bool {
        if primary >= 128 || self.occupied(primary) || self.active {
            return false;
        }
        self.peers.insert(primary, Box::new(device));
        true
    }
    pub fn device<D: Device>(&self, primary: u8) -> Option<&D> {
        (self.peers.get(&primary)?.as_ref() as &dyn Any).downcast_ref()
    }
    /// Present a complete address byte including the direction bit.
    /// A second call before STOP is a repeated START.
    pub fn address(&mut self, byte: u8) -> bool {
        if self.active {
            for peer in self.peers.values_mut() {
                peer.restart()
            }
        }
        self.active = true;
        self.reading = byte & 1 != 0;
        self.selected.clear();
        let address = byte >> 1;
        for (&primary, peer) in &mut self.peers {
            if peer.accepts(primary, address, self.reading) {
                peer.begin(address, self.reading);
                self.selected.push(primary);
            }
        }
        !self.selected.is_empty()
    }
    pub fn write(&mut self, value: u8) -> bool {
        if self.reading {
            return false;
        }
        // All listeners see the byte. A single driven-low ACK wins.
        let mut accepted = false;
        for primary in &self.selected {
            accepted |= self.peers.get_mut(primary).unwrap().write(value);
        }
        accepted
    }
    pub fn read(&mut self) -> Option<u8> {
        if !self.reading || self.selected.is_empty() {
            return None;
        }
        let mut value = 0xff;
        for primary in &self.selected {
            value &= self.peers.get_mut(primary).unwrap().read();
        }
        Some(value)
    }
    pub fn stop(&mut self) {
        self.end(true)
    }
    pub fn abort(&mut self) {
        self.end(false)
    }
    fn end(&mut self, completed: bool) {
        if self.active {
            for peer in self.peers.values_mut() {
                if completed { peer.stop() } else { peer.abort() }
            }
        }
        self.selected.clear();
        self.active = false;
        self.reading = false;
    }
}
