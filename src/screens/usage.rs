//! Screen 3: CPU bars, memory, swap, disk and a scrollable process list.

use super::{clamp_scroll, Screen};
use crate::{fmt, sys};
use std::collections::HashMap;
use std::time::Instant;

const BAR: usize = 20;
/// Per-core bars are shown up to this many cores; beyond that only the total.
const MAX_CORE_BARS: usize = 8;

struct Proc {
    name: String,
    cpu: Option<f64>,
    rss: u64,
}

pub struct Usage {
    prev_cpu: Option<sys::CpuStat>,
    cpu_total: Option<f64>,
    cores: Vec<Option<f64>>,
    mem: Option<sys::MemInfo>,
    disk: Option<sys::Disk>,
    prev_procs: Option<(Instant, HashMap<u32, u64>)>,
    procs: Vec<Proc>,
    sort_mem: bool,
    scroll: usize,
    clk_tck: f64,
    page: u64,
}

impl Default for Usage {
    fn default() -> Self {
        Usage {
            prev_cpu: None,
            cpu_total: None,
            cores: Vec::new(),
            mem: None,
            disk: None,
            prev_procs: None,
            procs: Vec::new(),
            sort_mem: false,
            scroll: 0,
            clk_tck: sys::clock_ticks() as f64,
            page: sys::page_size(),
        }
    }
}

impl Usage {
    fn sort(&mut self) {
        if self.sort_mem {
            self.procs.sort_by(|a, b| b.rss.cmp(&a.rss));
        } else {
            self.procs.sort_by(|a, b| {
                b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss))
            });
        }
    }
}

impl Screen for Usage {
    fn name(&self) -> &'static str {
        "Usage"
    }

    fn fast(&self) -> bool {
        true
    }

    fn refresh(&mut self, now: Instant) {
        // CPU
        let cur = sys::cpu_stat();
        match (&self.prev_cpu, &cur) {
            (Some(p), Some(c)) => {
                self.cpu_total = c.total.usage_since(&p.total);
                self.cores = c
                    .cores
                    .iter()
                    .enumerate()
                    .map(|(i, core)| p.cores.get(i).and_then(|pc| core.usage_since(pc)))
                    .collect();
            }
            (_, Some(c)) => {
                self.cpu_total = None;
                self.cores = vec![None; c.cores.len()];
            }
            (_, None) => {
                self.cpu_total = None;
                self.cores.clear();
            }
        }
        self.prev_cpu = cur;

        self.mem = sys::meminfo();
        self.disk = sys::disk("/");

        // Processes
        let list = sys::processes();
        let mut ticks_now: HashMap<u32, u64> = HashMap::with_capacity(list.len());
        let dt = self.prev_procs.as_ref().map(|(t0, _)| now.duration_since(*t0).as_secs_f64());
        self.procs = list
            .into_iter()
            .map(|p| {
                ticks_now.insert(p.pid, p.ticks);
                let cpu = match (&self.prev_procs, dt) {
                    (Some((_, prev)), Some(dt)) if dt > 0.0 => prev
                        .get(&p.pid)
                        .map(|&t0| p.ticks.saturating_sub(t0) as f64 / self.clk_tck / dt * 100.0),
                    _ => None,
                };
                Proc { name: p.comm, cpu, rss: p.rss_pages * self.page }
            })
            .collect();
        self.prev_procs = Some((now, ticks_now));
        self.sort();
    }

    fn drop_samples(&mut self) {
        self.prev_cpu = None;
        self.prev_procs = None;
        self.cpu_total = None;
        self.cores.iter_mut().for_each(|c| *c = None);
        self.procs.iter_mut().for_each(|p| p.cpu = None);
    }

    fn toggle(&mut self) {
        self.sort_mem = !self.sort_mem;
        self.scroll = 0;
        self.sort();
    }

    fn scroll(&mut self, delta: i32) {
        self.scroll = (self.scroll as i64 + delta as i64).max(0) as usize;
    }

    fn render(&mut self, width: usize, height: usize) -> Vec<String> {
        let mut l: Vec<String> = Vec::with_capacity(height);
        l.push(fmt::meter("cpu", self.cpu_total, BAR));
        if self.cores.len() <= MAX_CORE_BARS {
            for (i, c) in self.cores.iter().enumerate() {
                l.push(fmt::meter(&format!(" c{}", i), *c, BAR));
            }
        }
        match &self.mem {
            Some(m) => {
                l.push(fmt::meter("mem", Some(m.used() as f64 / m.total.max(1) as f64), BAR));
                let swap = if m.swap_total > 0 {
                    format!("swp {}/{}", fmt::bytes(m.swap_used()), fmt::bytes(m.swap_total))
                } else {
                    "swp none".to_string()
                };
                l.push(format!("    {}/{} {}", fmt::bytes(m.used()), fmt::bytes(m.total), swap));
            }
            None => {
                l.push(fmt::meter("mem", None, BAR));
                l.push("    n/a".into());
            }
        }
        l.push(match &self.disk {
            Some(d) if d.total > 0 => format!(
                "dsk {}/{} {}%",
                fmt::bytes(d.used),
                fmt::bytes(d.total),
                (d.used as f64 / d.total as f64 * 100.0).round() as u64
            ),
            _ => "dsk n/a".into(),
        });
        let (cpu_h, rss_h) = if self.sort_mem { ("cpu%", "rss*") } else { ("cpu%*", "rss") };
        l.push(format!("{:<17}{:>6} {:>7}", "proc", cpu_h, rss_h));

        let rows = height.saturating_sub(l.len());
        self.scroll = clamp_scroll(self.scroll, self.procs.len(), rows);
        for p in self.procs.iter().skip(self.scroll).take(rows) {
            let cpu = p.cpu.map(fmt::pct1).unwrap_or_else(|| "-".into());
            l.push(format!("{:<17}{:>6} {:>7}", fmt::ascii(&p.name, 16), cpu, fmt::bytes(p.rss)));
        }
        l.truncate(height);
        l.iter().map(|s| fmt::ascii(s, width)).collect()
    }
}
