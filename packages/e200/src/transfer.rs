//! Big-endian active byte lanes on the e200 data bus. See e200z0RM
//! table 6-10 and §6.4.1.6. A natural scalar can straddle a word. Both
//! accesses stay observable, and a fault on the first prevents the next.
use crate::{Bus, BusFault, Width};

fn lanes(bytes: u32) -> Width {
    match bytes {
        1 => Width::Byte,
        2 => Width::Half,
        3 => Width::Three,
        _ => unreachable!("a split beat has one to three bytes"),
    }
}

#[inline]
pub(crate) fn read(bus: &mut impl Bus, address: u32, width: Width) -> Result<u32, BusFault> {
    let head = 4 - (address & 3);
    if head >= width as u32 {
        return bus.read(address, width);
    }
    let tail = width as u32 - head;
    let high = bus.read(address, lanes(head))?;
    let low = bus.read(address.wrapping_add(head), lanes(tail))?;
    Ok((high << (8 * tail)) | low)
}

#[inline]
pub(crate) fn write(
    bus: &mut impl Bus,
    address: u32,
    width: Width,
    value: u32,
) -> Result<(), BusFault> {
    let head = 4 - (address & 3);
    if head >= width as u32 {
        return bus.write(address, width, value);
    }
    let tail = width as u32 - head;
    bus.write(address, lanes(head), value >> (8 * tail))?;
    bus.write(
        address.wrapping_add(head),
        lanes(tail),
        value & lanes(tail).mask(),
    )
}
