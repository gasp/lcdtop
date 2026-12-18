//! Parsers for the `/proc`, `/sys` and `/etc` text files the screens use.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
//! Pure functions over `&str` so they are unit-tested on any platform with the
//! captured samples in `tests/fixtures/`.

use std::net::Ipv4Addr;

/// Jiffies of one CPU line of `/proc/stat`, pre-summed into busy and idle time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub busy: u64,
    pub idle: u64,
}

impl CpuTimes {
    pub fn total(&self) -> u64 {
        self.busy + self.idle
    }

    /// Busy fraction between two samples, `None` when no time elapsed.
    pub fn usage_since(&self, prev: &CpuTimes) -> Option<f64> {
        let total = self.total().checked_sub(prev.total())?;
        if total == 0 {
            return None;
        }
        let busy = self.busy.saturating_sub(prev.busy);
        Some(busy as f64 / total as f64)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuStat {
    pub total: CpuTimes,
    pub cores: Vec<CpuTimes>,
}

/// Parse `/proc/stat`: the aggregate `cpu` line plus one entry per `cpuN` line.
pub fn proc_stat(text: &str) -> Option<CpuStat> {
    let mut stat = CpuStat::default();
    let mut have_total = false;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(name) = it.next() else { continue };
        if !name.starts_with("cpu") {
            continue;
        }
        let v: Vec<u64> = it.map(|f| f.parse().unwrap_or(0)).collect();
        if v.len() < 4 {
            continue;
        }
        let get = |i: usize| v.get(i).copied().unwrap_or(0);
        // user nice system idle iowait irq softirq steal
        let times = CpuTimes {
            busy: get(0) + get(1) + get(2) + get(5) + get(6) + get(7),
            idle: get(3) + get(4),
        };
        if name == "cpu" {
            stat.total = times;
            have_total = true;
        } else {
            stat.cores.push(times);
        }
    }
    have_total.then_some(stat)
}

/// Bytes, from `/proc/meminfo` (which reports kB).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl MemInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

pub fn meminfo(text: &str) -> Option<MemInfo> {
    let mut m = MemInfo::default();
    let mut seen = 0;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kb: u64 = match rest.split_whitespace().next().and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        let bytes = kb * 1024;
        match key {
            "MemTotal" => m.total = bytes,
            "MemAvailable" => m.available = bytes,
            "SwapTotal" => m.swap_total = bytes,
            "SwapFree" => m.swap_free = bytes,
            _ => continue,
        }
        seen += 1;
    }
    (seen >= 2 && m.total > 0).then_some(m)
}

/// `/proc/loadavg` -> 1, 5 and 15 minute averages.
pub fn loadavg(text: &str) -> Option<(f64, f64, f64)> {
    let mut it = text.split_whitespace();
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    Some((a, b, c))
}

/// `/proc/uptime` -> seconds since boot.
pub fn uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// Byte counters of one `/proc/net/dev` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetDev {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// Parse `/proc/net/dev`, skipping `lo`.
pub fn net_dev(text: &str) -> Vec<NetDev> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name == "lo" {
            continue;
        }
        let f: Vec<u64> = rest
            .split_whitespace()
            .map(|v| v.parse().unwrap_or(0))
            .collect();
        if f.len() < 16 {
            continue;
        }
        out.push(NetDev {
            name: name.to_string(),
            rx_bytes: f[0],
            tx_bytes: f[8],
        });
    }
    out
}

/// Default route from `/proc/net/route`: `(interface, gateway)`.
pub fn default_gateway(text: &str) -> Option<(String, Ipv4Addr)> {
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || f[1] != "00000000" {
            continue;
        }
        let flags = u32::from_str_radix(f[3], 16).unwrap_or(0);
        if flags & 0x2 == 0 {
            continue; // RTF_GATEWAY not set
        }
        let gw = u32::from_str_radix(f[2], 16).ok()?;
        // Little-endian hex: 0101A8C0 is 192.168.1.1.
        return Some((f[0].to_string(), Ipv4Addr::from(gw.swap_bytes())));
    }
    None
}

/// Signal quality of one wireless interface from `/proc/net/wireless`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wireless {
    pub name: String,
    pub link: i32,
    /// dBm on most drivers.
    pub level: i32,
}

pub fn wireless(text: &str) -> Vec<Wireless> {
    let mut out = Vec::new();
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 3 {
            continue;
        }
        let num = |s: &str| {
            s.trim_end_matches('.')
                .parse::<f64>()
                .ok()
                .map(|v| v as i32)
        };
        let (Some(link), Some(level)) = (num(f[1]), num(f[2])) else {
            continue;
        };
        out.push(Wireless {
            name: name.trim().to_string(),
            link,
            level,
        });
    }
    out
}

/// `nameserver` entries of `/etc/resolv.conf`.
pub fn resolv_conf(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            (it.next()? == "nameserver").then(|| it.next())?
        })
        .map(str::to_string)
        .collect()
}

/// `PRETTY_NAME` (or `NAME`) from `/etc/os-release`, unquoted.
pub fn os_release(text: &str) -> Option<String> {
    let mut name = None;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"').to_string();
        match k.trim() {
            "PRETTY_NAME" => return Some(v),
            "NAME" => name = Some(v),
            _ => {}
        }
    }
    name
}

/// The fields of `/proc/<pid>/stat` the usage screen needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcStat {
    pub pid: u32,
    pub comm: String,
    /// `utime + stime` in clock ticks.
    pub ticks: u64,
    /// Resident set size in pages.
    pub rss_pages: u64,
}

/// Parse one `/proc/<pid>/stat` line. `comm` may contain spaces and parentheses,
/// so the split happens at the last `)`.
pub fn pid_stat(text: &str) -> Option<ProcStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let pid = text[..open].trim().parse().ok()?;
    let comm = text[open + 1..close].to_string();
    let f: Vec<&str> = text[close + 1..].split_whitespace().collect();
    // f[0] is the state (field 3); utime is field 14, stime 15, rss 24.
    if f.len() < 22 {
        return None;
    }
    let utime: u64 = f[11].parse().ok()?;
    let stime: u64 = f[12].parse().ok()?;
    let rss_pages: u64 = f[21].parse().ok()?;
    Some(ProcStat {
        pid,
        comm,
        ticks: utime + stime,
        rss_pages,
    })
}

/// `/sys/class/thermal/thermal_zone0/temp` -> millidegrees C.
pub fn temp_millic(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

/// `get_throttled` -> raw bits (`0x50000`).
pub fn throttled(text: &str) -> Option<u32> {
    let t = text.trim();
    let hex = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    u32::from_str_radix(hex, 16).ok()
}

/// Short, 32-column friendly description of the throttle bits:
/// bits 0-3 = now (uv, cap, thr, tmp), bits 16-19 = since boot.
pub fn describe_throttled(bits: u32) -> String {
    const NAMES: [&str; 4] = ["uv", "cap", "thr", "tmp"];
    let flags = |shift: u32| -> String {
        let v: Vec<&str> = (0..4)
            .filter(|i| bits & (1 << (i + shift)) != 0)
            .map(|i| NAMES[i as usize])
            .collect();
        if v.is_empty() {
            "-".to_string()
        } else {
            v.join(",")
        }
    };
    format!("now:{} past:{}", flags(0), flags(16))
}

/// A NetworkManager device from `nmcli -t -f DEVICE,TYPE,STATE device`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NmDevice {
    pub name: String,
    /// `ethernet`, `wifi`, `loopback`, `wifi-p2p`...
    pub kind: String,
    /// `connected`, `disconnected`, `unavailable` (no cable), `unmanaged`...
    pub state: String,
}

impl NmDevice {
    pub fn connected(&self) -> bool {
        self.state.starts_with("connected")
    }
}

/// Split one `nmcli -t` line on its unescaped colons (`\:` is a literal one).
fn nmcli_fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.last_mut().expect("never empty").push(n);
                }
            }
            ':' => out.push(String::new()),
            c => out.last_mut().expect("never empty").push(c),
        }
    }
    out
}

pub fn nmcli_devices(text: &str) -> Vec<NmDevice> {
    text.lines()
        .filter_map(|l| {
            let f = nmcli_fields(l);
            (f.len() >= 3).then(|| NmDevice {
                name: f[0].clone(),
                kind: f[1].clone(),
                state: f[2].clone(),
            })
        })
        .collect()
}

/// One unit from `systemctl show -p Id,LoadState,ActiveState`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitState {
    pub id: String,
    /// The unit file exists (LoadState=loaded).
    pub loaded: bool,
    /// Running, or on its way there.
    pub active: bool,
}

/// `systemctl show` output for several units: one block of `Key=value` lines
/// per unit, in the order asked, separated by blank lines. A unit that does
/// not exist still gets a block (LoadState=not-found).
pub fn systemctl_show(text: &str) -> Vec<UnitState> {
    text.split("\n\n")
        .filter(|b| !b.trim().is_empty())
        .map(|block| {
            let mut u = UnitState::default();
            for line in block.lines() {
                match line.split_once('=') {
                    Some(("Id", v)) => u.id = v.to_string(),
                    Some(("LoadState", v)) => u.loaded = v == "loaded",
                    Some(("ActiveState", v)) => {
                        u.active = matches!(v, "active" | "reloading" | "activating")
                    }
                    _ => {}
                }
            }
            u
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(name: &str) -> String {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        std::fs::read_to_string(format!("{p}{name}")).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn stat_from_pi() {
        let s = proc_stat(&fx("stat")).unwrap();
        assert_eq!(s.cores.len(), 4);
        // cpu  12325 15 8849 3431208 937 0 69 0 0 0
        assert_eq!(s.total.busy, 12325 + 15 + 8849 + 0 + 69 + 0);
        assert_eq!(s.total.idle, 3431208 + 937);
        assert_eq!(s.cores[0].busy, 3159 + 15 + 1630 + 14);
        let later = CpuTimes {
            busy: s.total.busy + 50,
            idle: s.total.idle + 50,
        };
        assert!((later.usage_since(&s.total).unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(s.total.usage_since(&s.total), None);
        assert_eq!(proc_stat("garbage"), None);
    }

    #[test]
    fn meminfo_from_pi() {
        let m = meminfo(&fx("meminfo")).unwrap();
        assert_eq!(m.total, 943_128 * 1024);
        assert!(m.available > 0 && m.available < m.total);
        assert_eq!(m.swap_total, 943_100 * 1024);
        assert!(m.used() > 0);
        assert_eq!(meminfo(""), None);
    }

    #[test]
    fn loadavg_and_uptime() {
        let (a, b, c) = loadavg(&fx("loadavg")).unwrap();
        assert!(a >= 0.0 && b >= 0.0 && c >= 0.0);
        assert!(uptime(&fx("uptime")).unwrap() > 0.0);
        assert_eq!(loadavg("x"), None);
        assert_eq!(uptime(""), None);
    }

    #[test]
    fn net_dev_from_pi() {
        let d = net_dev(&fx("net_dev"));
        assert_eq!(d.len(), 1, "lo must be skipped");
        assert_eq!(d[0].name, "eth0");
        assert_eq!(d[0].rx_bytes, 1_273_168);
        assert_eq!(d[0].tx_bytes, 1_306_040);
    }

    #[test]
    fn route_from_pi() {
        let (ifname, gw) = default_gateway(&fx("net_route")).unwrap();
        assert_eq!(ifname, "eth0");
        assert_eq!(gw, Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(default_gateway("Iface\tDestination\n"), None);
    }

    #[test]
    fn wireless_from_pi_and_sample() {
        assert!(wireless(&fx("net_wireless")).is_empty());
        let sample = "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n wlan0: 0000   70.  -40.  -256        0      0      0      0      0        0\n";
        let w = wireless(sample);
        assert_eq!(
            w,
            vec![Wireless {
                name: "wlan0".into(),
                link: 70,
                level: -40
            }]
        );
    }

    #[test]
    fn resolv_and_os_release() {
        assert_eq!(
            resolv_conf(&fx("resolv.conf")),
            vec!["192.168.1.1", "fde3:f9:30d6::1"]
        );
        assert_eq!(
            os_release(&fx("os-release")).unwrap(),
            "Raspbian GNU/Linux 13 (trixie)"
        );
        assert_eq!(os_release("NAME=\"X\"\n").unwrap(), "X");
        assert_eq!(os_release(""), None);
    }

    #[test]
    fn pid_stat_from_pi() {
        let p = pid_stat(&fx("pid1_stat")).unwrap();
        assert_eq!(p.pid, 1);
        assert_eq!(p.comm, "systemd");
        assert_eq!(p.ticks, 2184 + 581);
        assert_eq!(p.rss_pages, 2857);
        let b = pid_stat(&fx("bash_stat")).unwrap();
        assert_eq!(b.comm, "bash");
        assert_eq!(b.ticks, 0 + 1);
        assert_eq!(b.rss_pages, 725);
    }

    #[test]
    fn pid_stat_with_odd_comm() {
        let line = "42 (a b (c)) S 1 42 42 0 -1 4194560 1 2 3 4 10 20 0 0 20 0 1 0 100 2000 77 4294967295 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0 0";
        let p = pid_stat(line).unwrap();
        assert_eq!(p.comm, "a b (c)");
        assert_eq!(p.ticks, 30);
        assert_eq!(p.rss_pages, 77);
        assert_eq!(pid_stat("42 (x) S 1"), None);
    }

    #[test]
    fn temp_and_throttled() {
        assert_eq!(temp_millic(&fx("temp")), Some(36856));
        assert_eq!(throttled("0x50000\n"), Some(0x50000));
        assert_eq!(describe_throttled(0x50000), "now:- past:uv,thr");
        assert_eq!(describe_throttled(0x0), "now:- past:-");
        assert_eq!(describe_throttled(0x5), "now:uv,thr past:-");
        assert_eq!(throttled("nope"), None);
    }

    #[test]
    fn systemctl_show_blocks_in_order() {
        let text = "Id=ssh.service\nLoadState=loaded\nActiveState=active\n\n\
                    Id=ssh.socket\nLoadState=loaded\nActiveState=inactive\n\n\
                    Id=nginx.service\nLoadState=not-found\nActiveState=inactive\n";
        let u = systemctl_show(text);
        assert_eq!(u.len(), 3);
        assert_eq!(
            u[0],
            UnitState {
                id: "ssh.service".into(),
                loaded: true,
                active: true
            }
        );
        assert!(u[1].loaded && !u[1].active);
        assert!(!u[2].loaded);
    }

    #[test]
    fn nmcli_devices_split_on_unescaped_colons() {
        let text = "eth0:ethernet:connected\nlo:loopback:connected (externally)\n\
                    wlan0:wifi:disconnected\nodd\\:name:ethernet:unavailable\n";
        let d = nmcli_devices(text);
        assert_eq!(d.len(), 4);
        assert_eq!(
            d[0],
            NmDevice {
                name: "eth0".into(),
                kind: "ethernet".into(),
                state: "connected".into()
            }
        );
        assert!(d[1].connected());
        assert!(!d[2].connected());
        assert_eq!(d[3].name, "odd:name");
    }
}
