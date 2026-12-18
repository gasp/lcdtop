//! libc-backed sources that behave the same on Linux and macOS.

use super::{Disk, Iface};
use std::ffi::CStr;
use std::net::Ipv4Addr;

pub(super) fn cstr_to_string(buf: &[libc::c_char]) -> String {
    // SAFETY: the buffer is NUL-terminated by the caller's zero initialisation.
    let bytes = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_bytes();
    String::from_utf8_lossy(bytes).into_owned()
}

/// Kernel release string (`uname -r`).
pub fn kernel() -> Option<String> {
    // SAFETY: utsname is plain data, fully written by uname on success.
    unsafe {
        let mut u: libc::utsname = std::mem::zeroed();
        (libc::uname(&mut u) == 0).then(|| cstr_to_string(&u.release))
    }
}

/// `statvfs` of `path`.
pub fn disk(path: &str) -> Option<Disk> {
    let c = std::ffi::CString::new(path).ok()?;
    // SAFETY: statvfs fills the struct on success.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 {
            return None;
        }
        let frsize = s.f_frsize as u64;
        let total = s.f_blocks as u64 * frsize;
        let free = s.f_bfree as u64 * frsize;
        Some(Disk {
            total,
            used: total.saturating_sub(free),
        })
    }
}

/// Interfaces and their first IPv4 address, from `getifaddrs`. `lo` is skipped.
pub fn ifaces() -> Vec<Iface> {
    let mut out: Vec<Iface> = Vec::new();
    // SAFETY: standard getifaddrs/freeifaddrs pairing; the list is only read.
    unsafe {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut p = list;
        while !p.is_null() {
            let ifa = &*p;
            p = ifa.ifa_next;
            if ifa.ifa_name.is_null() {
                continue;
            }
            let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
            if name == "lo" || name == "lo0" {
                continue;
            }
            let flags = ifa.ifa_flags as libc::c_int;
            let entry = match out.iter_mut().find(|i| i.name == name) {
                Some(e) => e,
                None => {
                    out.push(Iface {
                        name: name.clone(),
                        ..Default::default()
                    });
                    out.last_mut().unwrap()
                }
            };
            entry.up |= flags & libc::IFF_UP != 0;
            entry.running |= flags & libc::IFF_RUNNING != 0;
            if !ifa.ifa_addr.is_null()
                && (*ifa.ifa_addr).sa_family as libc::c_int == libc::AF_INET
                && entry.ipv4.is_none()
            {
                let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                entry.ipv4 = Some(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)));
            }
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Clock ticks per second for `/proc/<pid>/stat` times.
pub fn clock_ticks() -> u64 {
    // SAFETY: sysconf has no preconditions.
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v > 0 {
        v as u64
    } else {
        100
    }
}

/// Online CPUs, for scaling the load average.
pub fn cpu_count() -> usize {
    // SAFETY: sysconf has no preconditions.
    let v = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
    if v > 0 {
        v as usize
    } else {
        1
    }
}

pub fn page_size() -> u64 {
    // SAFETY: sysconf has no preconditions.
    let v = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if v > 0 {
        v as u64
    } else {
        4096
    }
}

/// Unblank the Linux console at `path` (the `setterm --blank poke` sequence).
/// Keys that come through `screen` from ssh never reach the console keyboard,
/// so this gives them the same wake effect as the hat buttons. Errors are
/// ignored: on another host or without permission it simply does nothing.
pub fn poke_console(path: &str) {
    if path.is_empty() {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.write_all(b"\x1b[13]");
    }
}

/// Backlight power state from sysfs: `0` = on, `4` = powered down (blanked).
/// `None` when the file is missing or unreadable, which callers treat as awake.
pub fn backlight_power(path: &str) -> Option<u8> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Write the backlight power state (`0` = on, `4` = off). Needs write access
/// to the sysfs file, which the udev rule from `install.sh --system` grants
/// the `video` group.
pub fn set_backlight_power(path: &str, value: u8) -> std::io::Result<()> {
    std::fs::write(path, format!("{value}\n"))
}
