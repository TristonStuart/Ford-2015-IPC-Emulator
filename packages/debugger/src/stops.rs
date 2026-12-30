//! Host-side stop conditions. This observer receives PCs and boundary
//! facts by value. It has no way to mutate the CPU, memory or timeline.
use std::{collections::VecDeque, fmt, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Pc(u32),
    Reset,
    Standby,
    BusOff(u8),
    Exception,
    Interrupt(Option<u16>),
    Scan,
}
impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pc(pc) => write!(f, "0x{pc:08x}"),
            Self::Interrupt(Some(n)) => write!(f, "irq@{n}"),
            Self::Interrupt(None) => f.write_str("irq"),
            Self::Exception => f.write_str("exception"),
            Self::Reset => f.write_str("reset"),
            Self::Standby => f.write_str("standby"),
            Self::BusOff(bus) => write!(f, "bus-off@{bus}"),
            Self::Scan => f.write_str("scan"),
        }
    }
}
impl FromStr for Target {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "reset" => Ok(Self::Reset),
            "standby" => Ok(Self::Standby),
            "bus-off@0" => Ok(Self::BusOff(0)),
            "bus-off@1" => Ok(Self::BusOff(1)),
            "exception" => Ok(Self::Exception),
            "scan" => Ok(Self::Scan),
            "irq" => Ok(Self::Interrupt(None)),
            _ if s.starts_with("irq@") => s[4..]
                .parse()
                .map(|n| Self::Interrupt(Some(n)))
                .map_err(|_| "expected decimal interrupt vector"),
            _ => {
                let hex = s
                    .strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .unwrap_or(s);
                let pc = u32::from_str_radix(hex, 16).map_err(
                    |_| "expected a hex PC, standby, reset, exception, irq, irq@N, bus-off@0, bus-off@1 or scan",
                )?;
                if pc & 1 != 0 {
                    return Err("VLE instruction addresses must be even");
                }
                Ok(Self::Pc(pc))
            }
        }
    }
}

/// Position immediately before a requested fetch or after processing a
/// board event. An instruction that faults may leave retired unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub pc: u32,
    pub tick: u64,
    pub retired: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub target: Target,
    pub position: Position,
}

#[derive(Debug, Clone, Default)]
pub struct Control {
    target: Option<Target>,
    hit: Option<Hit>,
    depth: usize,
    history: VecDeque<Position>,
}
impl Control {
    /// One pending stop. A hit disarms it. Resuming from that PC can
    /// execute the pending instruction without a skip or a memory patch.
    pub fn arm(&mut self, t: Option<Target>) {
        self.target = t;
        self.hit = None
    }
    pub fn target(&self) -> Option<Target> {
        self.target
    }
    pub fn hit(&self) -> Option<Hit> {
        self.hit
    }
    pub fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
        while self.history.len() > depth {
            self.history.pop_front();
        }
    }
    pub fn depth(&self) -> usize {
        self.depth
    }
    pub fn history(&self) -> &VecDeque<Position> {
        &self.history
    }
    pub fn resume(&mut self) {
        self.hit = None
    }
    #[inline]
    pub fn record(&mut self, pc: u32, tick: u64, retired: u64) {
        if self.depth == 0 {
            return;
        }
        if self.history.len() >= self.depth {
            self.history.pop_front();
        }
        self.history.push_back(Position { pc, tick, retired })
    }
    pub fn reached(&mut self, actual: Target, position: Position) -> bool {
        if self.target != Some(actual)
            && !matches!(
                (self.target, actual),
                (Some(Target::Interrupt(None)), Target::Interrupt(Some(_)))
            )
        {
            return false;
        }
        self.hit = Some(Hit {
            target: actual,
            position,
        });
        self.target = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_display_are_inverses() {
        for name in [
            "0x00000000",
            "0xabcde012",
            "irq",
            "irq@184",
            "reset",
            "standby",
            "bus-off@0",
            "bus-off@1",
            "exception",
            "scan",
        ] {
            assert_eq!(name.parse::<Target>().unwrap().to_string(), name);
        }
        for s in [
            "bus-off@2",
            "bus-off",
            "1",
            "0x",
            "irq@x",
            "irq@70000",
            "0x100000000",
            "other",
        ] {
            assert!(s.parse::<Target>().is_err());
        }
    }
    #[test]
    fn history_handles_shrinking_and_nonretirement() {
        let mut c = Control::default();
        c.set_depth(3);
        for i in 0..5 {
            c.record(100 + 2 * i, 4 * i as u64, 0)
        }
        assert_eq!(c.history().front().unwrap().pc, 104);
        c.set_depth(2);
        assert_eq!(c.history().front().unwrap().pc, 106);
        c.set_depth(0);
        c.record(0, 0, 0);
        assert!(c.history().is_empty())
    }
}
