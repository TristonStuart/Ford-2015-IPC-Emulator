//! Special-purpose register selector semantics for the e200z0h profile.
//! PXD10RM figures 14-2 / 14-3, e200z0RM tables 2-8 through 2-14.
use crate::{Registers, StepError, decode::Special};

/// Values supplied by the package or SoC. Treat the core number of
/// a single-core instance as zero. Revision values need a board input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub core: u8,
    pub processor_version: Option<u32>,
    pub system_version: Option<u32>,
}

impl Special {
    pub(crate) fn from_spr(number: u16) -> Self {
        use Special::*;
        match number {
            1 => Xer,
            8 => Lr,
            9 => Ctr,
            26 => Srr0,
            27 => Srr1,
            48 => Pid,
            58 => Csrr0,
            59 => Csrr1,
            61 => Dear,
            62 => Esr,
            63 => Ivpr,
            272 => Sprg0,
            273 => Sprg1,
            286 => Pir,
            287 => Pvr,
            515 => L1cfg,
            572 => Mcsr,
            574 => Dsrr0,
            575 => Dsrr1,
            1008 => Hid0,
            1009 => Hid1,
            1013 => Bucsr,
            1015 => Mmucfg,
            1023 => Svr,
            // [UNIMPLEMENTED SPR-01] Known debug registers must not
            // masquerade as absent registers or pretend to have effects.
            304 | 308..=310 | 312..=319 | 561 => Debug(number),
            _ => Absent(number),
        }
    }
    pub(crate) fn privileged(self) -> bool {
        use Special::*;
        match self {
            Lr | Ctr | Cr | Xer | L1cfg => false,
            // Table 2-11 numbers a ten-bit selector from the MSB.
            Absent(n) => n & 0x10 != 0,
            _ => true,
        }
    }
    pub(crate) fn read_only(self) -> bool {
        matches!(
            self,
            Self::Pir | Self::Pvr | Self::Svr | Self::L1cfg | Self::Mmucfg
        )
    }
}
impl Registers {
    pub const DEBUG_APU: u32 = 1 << 8;
    pub const ICR: u32 = 1 << 17;
    pub const ATS: u32 = 1 << 7;
    pub const CLEAR_DEBUG_MACHINE_CHECK: u32 = 1 << 9;

    fn storage(&mut self, s: Special) -> &mut u32 {
        use Special::*;
        match s {
            Lr => &mut self.lr,
            Ctr => &mut self.ctr,
            Cr => &mut self.cr,
            Msr => &mut self.msr,
            Xer => &mut self.xer,
            Srr0 => &mut self.srr0,
            Srr1 => &mut self.srr1,
            Csrr0 => &mut self.csrr0,
            Csrr1 => &mut self.csrr1,
            Dsrr0 => &mut self.dsrr0,
            Dsrr1 => &mut self.dsrr1,
            Dear => &mut self.dear,
            Esr => &mut self.esr,
            Mcsr => &mut self.mcsr,
            Ivpr => &mut self.ivpr,
            Sprg0 => &mut self.sprg0,
            Sprg1 => &mut self.sprg1,
            Pid => &mut self.pid,
            Hid0 => &mut self.hid0,
            Hid1 => &mut self.hid1,
            Bucsr => &mut self.bucsr,
            _ => unreachable!("non-storage register dispatched to storage"),
        }
    }
    pub(crate) fn read_special(&mut self, s: Special, id: Identity) -> Result<u32, StepError> {
        use Special::*;
        // [ASSUMPTION SPR-02] No revision is inferred from the
        // filename or firmware. Preserve unknown revision reads as gaps.
        Ok(match s {
            Pir => id.core.into(),
            Pvr => id
                .processor_version
                .ok_or(StepError::MissingIdentity(287))?,
            Svr => id.system_version.ok_or(StepError::MissingIdentity(1023))?,
            L1cfg => 0,
            Mmucfg => 3,
            Debug(n) => return Err(StepError::UnsupportedRegister(n)),
            _ => *self.storage(s),
        })
    }
    pub(crate) fn write_special(&mut self, s: Special, v: u32) -> Result<(), StepError> {
        use Special::*;
        match s {
            Mcsr => self.mcsr &= !v,
            Pid => self.pid = v & 255,
            Ivpr => self.ivpr = v & 0xffff_f000,
            // [MODEL SPR-03] Implement writable control bits. There
            // is no branch target buffer or external SYSCTL consumer.
            Hid0 => self.hid0 = v & 0x80e3_1f00,
            Hid1 => self.hid1 = (self.hid1 & Self::ATS) | (v & 0xff00),
            Bucsr => self.bucsr = v & 1,
            Debug(n) => return Err(StepError::UnsupportedRegister(n)),
            _ => *self.storage(s) = v,
        }
        Ok(())
    }
}
