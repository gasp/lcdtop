//! Screen 2: interfaces with IPv4 and traffic, gateway, DNS, wifi signal.

use super::{clamp_scroll, window, Screen};
use crate::{fmt, sys};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
struct Rate {
    rx: u64,
    tx: u64,
}

#[derive(Default)]
pub struct Network {
    prev: Option<(Instant, Vec<sys::NetDev>)>,
    counters: Vec<sys::NetDev>,
    rates: Vec<(String, Rate)>,
    ifaces: Vec<sys::Iface>,
    gateway: Option<(String, std::net::Ipv4Addr)>,
    dns: Vec<String>,
    wireless: Vec<sys::Wireless>,
    /// SSID per wireless interface, fetched once on `enter`.
    ssids: Vec<(String, Option<String>)>,
    show_totals: bool,
    scroll: usize,
}

impl Network {
    fn rate_for(&self, name: &str) -> Option<Rate> {
        self.rates.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
    }

    fn counters_for(&self, name: &str) -> Option<&sys::NetDev> {
        self.counters.iter().find(|d| d.name == name)
    }

    fn fetch_ssids(&mut self) {
        self.ssids = sys::net_dev()
            .into_iter()
            .filter(|d| sys::is_wireless(&d.name))
            .map(|d| {
                let s = sys::ssid(&d.name);
                (d.name, s)
            })
            .collect();
    }
}

impl Screen for Network {
    fn name(&self) -> &'static str {
        "Network"
    }

    fn enter(&mut self) {
        self.fetch_ssids();
    }

    fn refresh(&mut self, now: Instant) {
        let counters = sys::net_dev();
        self.rates.clear();
        if let Some((t0, prev)) = &self.prev {
            let dt = now.duration_since(*t0).as_secs_f64();
            if dt > 0.0 {
                for d in &counters {
                    if let Some(p) = prev.iter().find(|p| p.name == d.name) {
                        let rx = (d.rx_bytes.saturating_sub(p.rx_bytes) as f64 / dt) as u64;
                        let tx = (d.tx_bytes.saturating_sub(p.tx_bytes) as f64 / dt) as u64;
                        self.rates.push((d.name.clone(), Rate { rx, tx }));
                    }
                }
            }
        }
        self.prev = Some((now, counters.clone()));
        self.counters = counters;
        self.ifaces = sys::ifaces();
        self.gateway = sys::default_gateway();
        self.dns = sys::dns_servers();
        self.wireless = sys::wireless();
    }

    fn drop_samples(&mut self) {
        self.prev = None;
        self.rates.clear();
    }

    fn toggle(&mut self) {
        self.show_totals = !self.show_totals;
    }

    fn scroll(&mut self, delta: i32) {
        self.scroll = (self.scroll as i64 + delta as i64).max(0) as usize;
    }

    fn render(&mut self, width: usize, height: usize) -> Vec<String> {
        let mut l: Vec<String> = Vec::with_capacity(24);
        // Interfaces known to the kernel counters, in /proc/net/dev order;
        // fall back to getifaddrs if there are none.
        let mut names: Vec<String> = self.counters.iter().map(|d| d.name.clone()).collect();
        if names.is_empty() {
            names = self.ifaces.iter().map(|i| i.name.clone()).collect();
        }
        if names.is_empty() {
            l.push("no interfaces".into());
        }
        for name in &names {
            let iface = self.ifaces.iter().find(|i| &i.name == name);
            let state = match iface {
                Some(i) if i.up && i.running => "up",
                Some(i) if i.up => "nocarrier",
                Some(_) => "down",
                None => "n/a",
            };
            let ip = iface.and_then(|i| i.ipv4).map(|a| a.to_string()).unwrap_or_else(|| "-".into());
            l.push(format!("{} {} {}", name, state, ip));
            if self.show_totals {
                match self.counters_for(name) {
                    Some(c) => l.push(format!(" rx {:>6}  tx {:>6}", fmt::bytes(c.rx_bytes), fmt::bytes(c.tx_bytes))),
                    None => l.push(" rx    n/a  tx    n/a".into()),
                }
            } else {
                match self.rate_for(name) {
                    Some(r) => l.push(format!(" rx {:>7} tx {:>7}", fmt::rate(r.rx), fmt::rate(r.tx))),
                    None => l.push(" rx      -- tx      --".into()),
                }
            }
            if let Some(w) = self.wireless.iter().find(|w| &w.name == name) {
                let ssid = self
                    .ssids
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, s)| s.clone())
                    .unwrap_or_else(|| "n/a".into());
                l.push(format!(" sig {}dBm q{} {}", w.level, w.link, ssid));
            }
        }
        l.push(String::new());
        l.push(match &self.gateway {
            Some((ifn, gw)) => format!("gw {} {}", gw, ifn),
            None => "gw n/a".into(),
        });
        if self.dns.is_empty() {
            l.push("dns n/a".into());
        } else {
            for (i, d) in self.dns.iter().take(3).enumerate() {
                l.push(format!("{} {}", if i == 0 { "dns" } else { "   " }, d));
            }
        }
        l.push(String::new());
        l.push(format!("KEY3: {}", if self.show_totals { "totals" } else { "rates" }));
        self.scroll = clamp_scroll(self.scroll, l.len(), height);
        window(&l, self.scroll, width, height)
    }
}
