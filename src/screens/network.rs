//! Screen 2: one band per interface with rx/tx meters, then routing. The
//! meters are scaled to the fastest rate seen since the app started, so a
//! quiet link still shows movement and a busy one fills the bar.

use super::Screen;
use crate::{fmt, sys, theme, ui};
use ratatui::text::Line;
use std::time::Instant;

/// Floor for the meter scale, so idle noise does not fill the bar: 32 KiB/s.
const MIN_SCALE: f64 = 32.0 * 1024.0;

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
    /// Fastest rx/tx seen so far, per interface: the meter scale.
    peaks: Vec<(String, Rate)>,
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

    fn peak_for(&self, name: &str) -> Rate {
        self.peaks.iter().find(|(n, _)| n == name).map(|(_, r)| *r).unwrap_or_default()
    }

    fn counters_for(&self, name: &str) -> Option<&sys::NetDev> {
        self.counters.iter().find(|d| d.name == name)
    }

    fn note_peak(&mut self, name: &str, r: Rate) {
        match self.peaks.iter_mut().find(|(n, _)| n == name) {
            Some((_, p)) => {
                p.rx = p.rx.max(r.rx);
                p.tx = p.tx.max(r.tx);
            }
            None => self.peaks.push((name.to_string(), r)),
        }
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

    /// Interfaces worth reading first: carrying traffic, then up, loopback last.
    fn ordered_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.counters.iter().map(|d| d.name.clone()).collect();
        if names.is_empty() {
            names = self.ifaces.iter().map(|i| i.name.clone()).collect();
        }
        names.sort_by_key(|n| {
            let iface = self.ifaces.iter().find(|i| &i.name == n);
            let loopback = n == "lo";
            let running = iface.map(|i| i.up && i.running).unwrap_or(false);
            let addressed = iface.map(|i| i.ipv4.is_some()).unwrap_or(false);
            (loopback, !running, !addressed, n.clone())
        });
        names
    }

    fn traffic_lines(&self, name: &str, w: usize) -> Vec<Line<'static>> {
        if self.show_totals {
            return match self.counters_for(name) {
                Some(c) => vec![
                    ui::kv(" rx", 4, &format!("{:>6}", fmt::bytes(c.rx_bytes)), theme::VALUE, w),
                    ui::kv(" tx", 4, &format!("{:>6}", fmt::bytes(c.tx_bytes)), theme::VALUE, w),
                ],
                None => vec![
                    ui::kv(" rx", 4, "   n/a", theme::MUTED, w),
                    ui::kv(" tx", 4, "   n/a", theme::MUTED, w),
                ],
            };
        }
        match self.rate_for(name) {
            Some(r) => {
                let peak = self.peak_for(name);
                let scale = |v: u64, p: u64| (v as f64 / (p as f64).max(MIN_SCALE)).clamp(0.0, 1.0);
                let frx = scale(r.rx, peak.rx);
                let ftx = scale(r.tx, peak.tx);
                vec![
                    ui::meter(" rx ", Some(frx), &format!("{:>7}", fmt::rate(r.rx)), theme::STRONG, w),
                    ui::meter(" tx ", Some(ftx), &format!("{:>7}", fmt::rate(r.tx)), theme::STRONG, w),
                ]
            }
            None => vec![
                ui::meter(" rx ", None, "      --", theme::MUTED, w),
                ui::meter(" tx ", None, "      --", theme::MUTED, w),
            ],
        }
    }
}

impl Screen for Network {
    fn name(&self) -> &'static str {
        "net"
    }

    fn toggle_hint(&self) -> Option<&'static str> {
        Some(if self.show_totals { "totals" } else { "rates" })
    }

    fn enter(&mut self) {
        self.fetch_ssids();
    }

    fn refresh(&mut self, now: Instant) {
        let counters = sys::net_dev();
        self.rates.clear();
        let mut seen: Vec<(String, Rate)> = Vec::new();
        if let Some((t0, prev)) = &self.prev {
            let dt = now.duration_since(*t0).as_secs_f64();
            if dt > 0.0 {
                for d in &counters {
                    if let Some(p) = prev.iter().find(|p| p.name == d.name) {
                        let rx = (d.rx_bytes.saturating_sub(p.rx_bytes) as f64 / dt) as u64;
                        let tx = (d.tx_bytes.saturating_sub(p.tx_bytes) as f64 / dt) as u64;
                        let r = Rate { rx, tx };
                        self.rates.push((d.name.clone(), r));
                        seen.push((d.name.clone(), r));
                    }
                }
            }
        }
        for (name, r) in seen {
            self.note_peak(&name, r);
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

    fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let w = width;
        let mut l: Vec<Line<'static>> = Vec::with_capacity(24);
        let names = self.ordered_names();
        if names.is_empty() {
            l.push(ui::text("no interfaces", theme::MUTED, w));
        }
        for name in &names {
            let iface = self.ifaces.iter().find(|i| &i.name == name);
            let state = match iface {
                Some(i) if i.up && i.running => "up",
                Some(i) if i.up => "nocarrier",
                Some(_) => "down",
                None => "n/a",
            };
            let ip = iface.and_then(|i| i.ipv4).map(|a| a.to_string()).unwrap_or_else(|| state.into());
            l.push(ui::section(name, &ip, w));
            l.extend(self.traffic_lines(name, w));
            if let Some(wl) = self.wireless.iter().find(|wl| &wl.name == name) {
                let ssid = self
                    .ssids
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, s)| s.clone())
                    .unwrap_or_else(|| "n/a".into());
                // link quality is 0..70 on most drivers; treat it as the scale.
                let q = (wl.link as f64 / 70.0).clamp(0.0, 1.0);
                l.push(ui::kv(
                    " sig",
                    5,
                    &format!("{}dBm q{} {}", wl.level, wl.link, ssid),
                    theme::ramp_fg(1.0 - q),
                    w,
                ));
            }
        }
        l.push(ui::section("route", "", w));
        l.push(match &self.gateway {
            Some((ifn, gw)) => ui::kv("gw", 4, &format!("{} {}", gw, ifn), theme::VALUE, w),
            None => ui::kv("gw", 4, "n/a", theme::MUTED, w),
        });
        if self.dns.is_empty() {
            l.push(ui::kv("dns", 4, "n/a", theme::MUTED, w));
        } else {
            for (i, d) in self.dns.iter().take(3).enumerate() {
                l.push(ui::kv(if i == 0 { "dns" } else { "" }, 4, d, theme::VALUE, w));
            }
        }
        self.scroll = ui::clamp_scroll(self.scroll, l.len(), height);
        ui::window(l, self.scroll, height)
    }
}
