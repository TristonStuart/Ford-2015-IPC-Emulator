//! Big-endian active byte lanes on the e200 data bus. See e200z0RM
//! table 6-10 and §6.4.1.6. A natural scalar can straddle a word. Both
//! accesses stay observable, and a fault on the first prevents the next.
use crate::{Bus, BusFault, FaultKind, Width};

/// Work accepted before a held operand. This value belongs to the
/// issuing instruction and is discarded on reset or a terminal fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Progress {
    #[default]
    New,
    Head(u32),
    Multiple {
        next: u8,
        address: u32,
    },
}

fn lanes(bytes: u32) -> Width {
    match bytes {
        1 => Width::Byte,
        2 => Width::Half,
        3 => Width::Three,
        _ => unreachable!("a split beat has one to three bytes"),
    }
}

#[inline(always)]
pub(crate) fn read(
    bus: &mut impl Bus,
    address: u32,
    width: Width,
    state: &mut Progress,
) -> Result<u32, BusFault> {
    let head = 4 - (address & 3);
    if head >= width as u32 {
        return bus.read(address, width);
    }
    let tail = width as u32 - head;
    let high = if let Progress::Head(value) = *state {
        value
    } else {
        let v = bus.read(address, lanes(head))?;
        *state = Progress::Head(v);
        v
    };
    let low = bus.read(address.wrapping_add(head), lanes(tail))?;
    *state = Progress::New;
    Ok((high << (8 * tail)) | low)
}

#[inline(always)]
pub(crate) fn write(
    bus: &mut impl Bus,
    address: u32,
    width: Width,
    value: u32,
    state: &mut Progress,
) -> Result<(), BusFault> {
    let head = 4 - (address & 3);
    if head >= width as u32 {
        return bus.write(address, width, value);
    }
    let tail = width as u32 - head;
    if *state == Progress::New {
        bus.write(address, lanes(head), value >> (8 * tail))?;
        *state = Progress::Head(0)
    }
    bus.write(
        address.wrapping_add(head),
        lanes(tail),
        value & lanes(tail).mask(),
    )?;
    *state = Progress::New;
    Ok(())
}

/// Once a register has transferred, reading its value as an addressing
/// operand again could select a completely different effective address.
pub(crate) fn multiple(
    bus: &mut impl Bus,
    regs: &mut [u32; 32],
    load: bool,
    first: u8,
    base: u32,
    state: &mut Progress,
) -> Result<(), BusFault> {
    let (start, mut address) = match std::mem::take(state) {
        Progress::Multiple { next, address } => (next, address),
        _ => (first, base),
    };
    if address & 3 != 0 {
        return Err(BusFault {
            address,
            width: Width::Word,
            access: if load {
                crate::Access::Read
            } else {
                crate::Access::Write
            },
            kind: FaultKind::OperandAlignment,
        });
    }
    for index in start..32 {
        let slot = &mut regs[index as usize];
        let result = if load {
            bus.read(address, Width::Word).map(|v| *slot = v)
        } else {
            bus.write(address, Width::Word, *slot)
        };
        if let Err(fault) = result {
            if fault.kind == FaultKind::WaitState {
                *state = Progress::Multiple {
                    next: index,
                    address,
                };
            }
            return Err(fault);
        }
        address = address.wrapping_add(4)
    }
    Ok(())
}
