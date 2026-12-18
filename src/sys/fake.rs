//! Fake data for development on non-Linux hosts. Values drift slowly with time
//! so rates and bars move; interfaces come from the real `getifaddrs`.

use super::{CpuStat, MemInfo, NetDev, ProcStat, Wireless};
use crate::parse::CpuTimes;
use std::net::Ipv4Addr;
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fake clock ticks: 100 Hz, so two samples a few hundred ms apart differ.
fn ticks() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64 / 10)
        .unwrap_or(0)
}

pub fn model() -> Option<String> {
    Some("Raspberry Pi 2 Model B Rev 1.1".into())
}

pub fn os_name() -> Option<String> {
    Some("Raspbian GNU/Linux 13 (trixie)".into())
}

pub fn uptime_secs() -> Option<f64> {
    Some((3 * 86_400 + 4 * 3600 + 12 * 60) as f64 + (now() % 3600) as f64)
}

pub fn loadavg() -> Option<(f64, f64, f64)> {
    let t = (now() % 60) as f64 / 60.0;
    Some((0.10 + t, 0.08, 0.05))
}

pub fn cpu_temp_millic() -> Option<i64> {
    Some(36_856 + (now() % 10) as i64 * 100)
}

pub fn throttled() -> Option<u32> {
    Some(0x50000)
}

pub fn undervoltage_now() -> Option<bool> {
    Some(false)
}

pub fn cpu_stat() -> Option<CpuStat> {
    let t = ticks();
    // Each core is busy a different fraction of the time.
    let cores: Vec<CpuTimes> = (0..4u64)
        .map(|i| {
            let busy_frac = ((t / 500 + i * 7) % 10) as f64 / 10.0;
            CpuTimes {
                busy: (t as f64 * busy_frac) as u64,
                idle: (t as f64 * (1.0 - busy_frac)) as u64,
            }
        })
        .collect();
    let total = cores.iter().fold(CpuTimes::default(), |a, c| CpuTimes {
        busy: a.busy + c.busy,
        idle: a.idle + c.idle,
    });
    Some(CpuStat { total, cores })
}

pub fn meminfo() -> Option<MemInfo> {
    let total = 943_324 * 1024;
    Some(MemInfo {
        total,
        available: total - (212 + now() % 50) * 1024 * 1024,
        swap_total: 943_100 * 1024,
        swap_free: 943_100 * 1024,
    })
}

pub fn processes() -> Vec<ProcStat> {
    let t = ticks();
    let names = [
        "systemd",
        "screen",
        "bash",
        "lcdtop",
        "sshd-session",
        "dbus-daemon",
        "NetworkManager",
        "avahi-daemon",
        "cron",
        "rsyslogd",
        "systemd-journal",
        "polkitd",
        "wpa_supplicant",
        "kworker/u8:1",
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, n)| ProcStat {
            pid: 1 + i as u32 * 97,
            comm: n.to_string(),
            ticks: t * (14 - i as u64) / 30,
            rss_pages: 300 + (i as u64 * 541) % 4000,
        })
        .collect()
}

pub fn net_dev() -> Vec<NetDev> {
    let t = now();
    super::ifaces()
        .into_iter()
        .filter(|i| i.ipv4.is_some())
        .map(|i| NetDev {
            name: i.name,
            rx_bytes: t * 12_300 + 1_273_168,
            tx_bytes: t * 1_200 + 1_306_040,
        })
        .collect()
}

pub fn default_gateway() -> Option<(String, Ipv4Addr)> {
    let name = super::ifaces().into_iter().find(|i| i.ipv4.is_some())?.name;
    Some((name, Ipv4Addr::new(192, 168, 1, 1)))
}

pub fn dns_servers() -> Vec<String> {
    vec!["192.168.1.1".into(), "fde3:f9:30d6::1".into()]
}

pub fn wireless() -> Vec<Wireless> {
    super::ifaces()
        .into_iter()
        .filter(|i| i.name.starts_with("en0") || i.name.starts_with("wl"))
        .map(|i| Wireless {
            name: i.name,
            link: 70 - (now() % 20) as i32,
            level: -40 - (now() % 20) as i32,
        })
        .collect()
}

pub fn is_wireless(iface: &str) -> bool {
    iface.starts_with("en0") || iface.starts_with("wl")
}

pub fn ssid(_iface: &str) -> Option<String> {
    Some("FakeNet".into())
}

/// ssh and nginx exist and run; nothing else is installed.
pub fn unit_states(units: &[String]) -> Vec<super::UnitState> {
    units
        .iter()
        .map(|u| {
            let there = matches!(u.as_str(), "ssh.service" | "nginx.service");
            super::UnitState {
                id: u.clone(),
                loaded: there,
                active: there,
            }
        })
        .collect()
}

/// Everything is available, so the sys screen can be previewed.
pub fn can_run(_cmd: &str) -> bool {
    true
}

pub fn backlight_access(_path: &str) -> Result<(), &'static str> {
    Ok(())
}

/// The Pi's name, not the development machine's, so previews look like the panel.
pub fn hostname() -> Option<String> {
    Some("pibox".into())
}

pub fn lan_name() -> Option<String> {
    Some("pibox.local".into())
}

pub fn nm_devices() -> Option<Vec<super::NmDevice>> {
    let dev = |name: &str, kind: &str, state: &str| super::NmDevice {
        name: name.into(),
        kind: kind.into(),
        state: state.into(),
    };
    Some(vec![
        dev("eth0", "ethernet", "connected"),
        dev("lo", "loopback", "connected (externally)"),
    ])
}
