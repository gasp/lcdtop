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
    parse::throttled(&read("/sys/devices/platform/soc/soc:firmware/get_throttled")?)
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
    let Ok(dir) = fs::read_dir("/proc") else { return out };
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
    read("/proc/net/dev").map(|t| parse::net_dev(&t)).unwrap_or_default()
}

pub fn default_gateway() -> Option<(String, Ipv4Addr)> {
    parse::default_gateway(&read("/proc/net/route")?)
}

pub fn dns_servers() -> Vec<String> {
    read("/etc/resolv.conf").map(|t| parse::resolv_conf(&t)).unwrap_or_default()
}

pub fn wireless() -> Vec<Wireless> {
    read("/proc/net/wireless").map(|t| parse::wireless(&t)).unwrap_or_default()
}

/// Whether `iface` is a wireless interface (has a `wireless` sysfs directory).
pub fn is_wireless(iface: &str) -> bool {
    std::path::Path::new("/sys/class/net").join(iface).join("wireless").is_dir()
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
    if let Ok(o) = Command::new("wpa_cli").args(["-i", iface, "status"]).output() {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(s) = line.strip_prefix("ssid=") {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}
