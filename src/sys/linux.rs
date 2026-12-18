//! Linux data sources: `/proc`, `/sys`, `/etc`, read with `std` only.

use super::{CpuStat, MemInfo, NetDev, ProcStat, Wireless};
use crate::parse;
use std::fs;
use std::net::Ipv4Addr;

fn read(path: &str) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn model() -> Option<String> {
    let raw = fs::read("/proc/device-tree/model").ok()?;
    let s = String::from_utf8_lossy(&raw);
    let s = s.trim_end_matches('\0').trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub fn os_name() -> Option<String> {
    parse::os_release(&read("/etc/os-release")?)
}

pub fn uptime_secs() -> Option<f64> {
    parse::uptime(&read("/proc/uptime")?)
}

pub fn loadavg() -> Option<(f64, f64, f64)> {
    parse::loadavg(&read("/proc/loadavg")?)
}

pub fn cpu_temp_millic() -> Option<i64> {
    parse::temp_millic(&read("/sys/class/thermal/thermal_zone0/temp")?)
}

/// Firmware throttle bits, when the kernel exposes them without `vcgencmd`.
pub fn throttled() -> Option<u32> {
    parse::throttled(&read(
        "/sys/devices/platform/soc/soc:firmware/get_throttled",
    )?)
}

/// Under-voltage right now, from the `rpi_volt` hwmon (`in0_lcrit_alarm`).
pub fn undervoltage_now() -> Option<bool> {
    let dir = fs::read_dir("/sys/class/hwmon").ok()?;
    for e in dir.flatten() {
        let p = e.path();
        let name = fs::read_to_string(p.join("name")).ok()?;
        if name.trim() == "rpi_volt" {
            let v = fs::read_to_string(p.join("in0_lcrit_alarm")).ok()?;
            return Some(v.trim() == "1");
        }
    }
    None
}

pub fn cpu_stat() -> Option<CpuStat> {
    parse::proc_stat(&read("/proc/stat")?)
}

pub fn meminfo() -> Option<MemInfo> {
    parse::meminfo(&read("/proc/meminfo")?)
}

/// One `ProcStat` per numeric `/proc` entry that could be read.
pub fn processes() -> Vec<ProcStat> {
    let mut out = Vec::with_capacity(160);
    let Ok(dir) = fs::read_dir("/proc") else {
        return out;
    };
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let mut p = e.path();
        p.push("stat");
        if let Ok(text) = fs::read_to_string(&p) {
            if let Some(ps) = parse::pid_stat(&text) {
                out.push(ps);
            }
        }
    }
    out
}

pub fn net_dev() -> Vec<NetDev> {
    read("/proc/net/dev")
        .map(|t| parse::net_dev(&t))
        .unwrap_or_default()
}

pub fn default_gateway() -> Option<(String, Ipv4Addr)> {
    parse::default_gateway(&read("/proc/net/route")?)
}

pub fn dns_servers() -> Vec<String> {
    read("/etc/resolv.conf")
        .map(|t| parse::resolv_conf(&t))
        .unwrap_or_default()
}

pub fn wireless() -> Vec<Wireless> {
    read("/proc/net/wireless")
        .map(|t| parse::wireless(&t))
        .unwrap_or_default()
}

/// Whether `iface` is a wireless interface (has a `wireless` sysfs directory).
pub fn is_wireless(iface: &str) -> bool {
    std::path::Path::new("/sys/class/net")
        .join(iface)
        .join("wireless")
        .is_dir()
}

/// SSID via `iw` or `wpa_cli`. Spawns a process, so call it once per screen entry.
pub fn ssid(iface: &str) -> Option<String> {
    use std::process::Command;
    if let Ok(o) = Command::new("iw").args(["dev", iface, "link"]).output() {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(s) = line.trim().strip_prefix("SSID:") {
                return Some(s.trim().to_string());
            }
        }
    }
    if let Ok(o) = Command::new("wpa_cli")
        .args(["-i", iface, "status"])
        .output()
    {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(s) = line.strip_prefix("ssid=") {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}

/// State of each of `units` (full names, `ssh.service`), in the same order.
/// One `systemctl` run for all of them; empty when systemctl is missing.
pub fn unit_states(units: &[String]) -> Vec<super::UnitState> {
    let out = std::process::Command::new("systemctl")
        .args(["show", "-p", "Id,LoadState,ActiveState", "--"])
        .args(units)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => parse::systemctl_show(&String::from_utf8_lossy(&o.stdout)),
        Err(_) => Vec::new(),
    }
}

/// Whether `cmd` can be run (found in `$PATH`).
pub fn can_run(cmd: &str) -> bool {
    in_path(cmd)
}

/// Whether "screen off" can write the backlight: `Err` names what is missing.
pub fn backlight_access(path: &str) -> Result<(), &'static str> {
    if !std::path::Path::new(path).exists() {
        Err("no panel")
    } else if !writable(path) {
        Err("no perm")
    } else {
        Ok(())
    }
}

/// Whether this process may write `path` (by its real uid and gids).
fn writable(path: &str) -> bool {
    match std::ffi::CString::new(path) {
        // SAFETY: a valid NUL-terminated path; access() only reads it.
        Ok(c) => unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 },
        Err(_) => false,
    }
}

/// Whether `cmd` is an executable file in one of the `$PATH` directories.
fn in_path(cmd: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        std::fs::metadata(dir.join(cmd))
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

pub fn hostname() -> Option<String> {
    let mut buf = [0 as libc::c_char; 256];
    // SAFETY: buffer length is passed; leave one byte for the terminator.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr(), buf.len() - 1) };
    (rc == 0).then(|| super::cstr_to_string(&buf))
}

/// The name the box answers to on the LAN: `<host>.local` while avahi
/// publishes it over mDNS, the bare host name otherwise. Avahi renames on a
/// clash (`pibox-2.local`), which this does not see; that is rare enough.
pub fn lan_name() -> Option<String> {
    let host = hostname()?;
    if std::path::Path::new("/run/avahi-daemon/socket").exists() {
        Some(format!("{host}.local"))
    } else {
        Some(host)
    }
}

/// NetworkManager's devices, or None when nmcli is missing or fails.
pub fn nm_devices() -> Option<Vec<super::NmDevice>> {
    let out = std::process::Command::new("nmcli")
        .args(["-t", "-f", "DEVICE,TYPE,STATE", "device"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse::nmcli_devices(&String::from_utf8_lossy(&out.stdout)))
}
