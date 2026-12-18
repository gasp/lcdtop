//! Data sources. Linux reads `/proc` and `/sys`; other platforms get a fake
//! provider so the UI can be developed on a Mac. `common` holds the libc-based
//! calls that work everywhere.

use std::net::Ipv4Addr;

pub use crate::parse::{CpuStat, MemInfo, NetDev, NmDevice, ProcStat, UnitState, Wireless};

mod common;
pub use common::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
mod fake;
#[cfg(not(target_os = "linux"))]
pub use fake::*;

/// Root filesystem usage in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disk {
    pub total: u64,
    pub used: u64,
}

/// A network interface as seen by `getifaddrs`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Iface {
    pub name: String,
    pub up: bool,
    pub running: bool,
    pub ipv4: Option<Ipv4Addr>,
}

/// Default sysfs path of the panel backlight power state.
pub const BL_POWER_PATH: &str = "/sys/class/backlight/backlight_gpio/bl_power";
/// The console the panel shows; written to with `ESC [ 13 ]` to unblank it.
pub const CONSOLE_PATH: &str = "/dev/tty1";
