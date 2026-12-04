//! Screen 3: the btop-style one. Total CPU meter, a history graph, per-core
//! bars, memory/swap/disk meters and a scrollable process list.

use super::Screen;
use crate::{fmt, sys, theme, ui};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::collections::HashMap;
use std::time::Instant;

/// Tallest the CPU history graph gets, rows.
const GRAPH_H: usize = 4;
/// Rows the graph gives up before the process list goes below three entries.
const GRAPH_RESERVE: usize = 12;
/// Columns for the two right-hand process columns.
const CPU_W: usize = 6;
const RSS_W: usize = 7;

struct Proc {
    name: String,
    cpu: Option<f64>,
    rss: u64,
}

pub struct Usage {
    prev_cpu: Option<sys::CpuStat>,
    cpu_total: Option<f64>,
    /// Total CPU per sample, oldest first; the graph reads the tail.
    history: Vec<f64>,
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
            history: Vec::new(),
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

    /// Per-core bars side by side on one row, or nothing if they would be
    /// narrower than two cells each.
    fn core_row(&self, width: usize) -> Option<Line<'static>> {
        let n = self.cores.len();
        if n < 2 {
            return None;
        }
        let cell = width / n;
        if cell < 5 {
            return None;
        }
        let bar_w = cell - 3;
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(n * 4);
        for (i, c) in self.cores.iter().enumerate() {
            spans.push(Span::styled(format!("{}", i % 10), theme::MUTED));
            spans.push(Span::styled("[", theme::FRAME));
            spans.extend(ui::bar_spans(*c, bar_w));
            spans.push(Span::styled("]", theme::FRAME));
        }
        Some(ui::fit(spans, width, Style::default()))
    }

    fn proc_header(&self, width: usize) -> Line<'static> {
        let (cpu_h, rss_h) = if self.sort_mem { ("cpu%", "rss*") } else { ("cpu%*", "rss") };
        let name_w = width.saturating_sub(CPU_W + RSS_W + 1);
        let text = format!(
            "{:<nw$}{:>cw$} {:>rw$}",
            " proc",
            cpu_h,
            rss_h,
            nw = name_w,
            cw = CPU_W,
            rw = RSS_W
        );
        ui::fit(vec![Span::styled(text, theme::SECTION_TITLE)], width, theme::SECTION)
    }

    fn proc_row(&self, p: &Proc, width: usize) -> Line<'static> {
        let name_w = width.saturating_sub(CPU_W + RSS_W + 1);
        let (cpu_text, cpu_style) = match p.cpu {
            Some(c) => (fmt::pct1(c), theme::ramp_fg(c / 100.0)),
            None => ("-".to_string(), theme::MUTED),
        };
        ui::fit(
            vec![
                Span::styled(format!("{:<w$}", fmt::ascii(&p.name, name_w), w = name_w), theme::STRONG),
                Span::styled(format!("{:>w$}", cpu_text, w = CPU_W), cpu_style),
                Span::styled(format!(" {:>w$}", fmt::bytes(p.rss), w = RSS_W), theme::VALUE),
            ],
            width,
            Style::default(),
        )
    }
}

impl Screen for Usage {
    fn name(&self) -> &'static str {
        "usage"
    }

    fn toggle_hint(&self) -> Option<&'static str> {
        Some(if self.sort_mem { "by mem" } else { "by cpu" })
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
        if let Some(t) = self.cpu_total {
            self.history.push(t);
            // Keep a little more than the widest panel we might be drawn on.
            if self.history.len() > 256 {
                self.history.drain(..self.history.len() - 256);
            }
        }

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
        self.history.clear();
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

    fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let w = width;
        let mut l: Vec<Line<'static>> = Vec::with_capacity(height.max(1));

        // CPU
        let total = self.cpu_total.map(|t| t.clamp(0.0, 1.0));
        let cpu_right = match total {
            Some(t) => format!("{:>3}%", (t * 100.0).round() as u32),
            None => "n/a".to_string(),
        };
        l.push(ui::section("cpu", &cpu_right, w));
        l.push(ui::bar(total, w));
        let graph_h = GRAPH_H.min(height.saturating_sub(GRAPH_RESERVE));
        l.extend(ui::graph(&self.history, w, graph_h));
        if let Some(row) = self.core_row(w) {
            l.push(row);
        }

        // Memory, swap, disk
        match &self.mem {
            Some(m) => {
                let f = m.used() as f64 / m.total.max(1) as f64;
                l.push(ui::section("mem", &format!("{}/{}", fmt::bytes(m.used()), fmt::bytes(m.total)), w));
                l.push(ui::meter("mem ", Some(f), &format!("{:>4}%", (f * 100.0).round() as u32), theme::ramp_fg(f), w));
                if m.swap_total > 0 {
                    let s = m.swap_used() as f64 / m.swap_total as f64;
                    l.push(ui::meter("swp ", Some(s), &format!("{:>4}%", (s * 100.0).round() as u32), theme::ramp_fg(s), w));
                } else {
                    l.push(ui::kv("swp", 4, "none", theme::MUTED, w));
                }
            }
            None => {
                l.push(ui::section("mem", "n/a", w));
                l.push(ui::meter("mem ", None, " n/a", theme::MUTED, w));
                l.push(ui::kv("swp", 4, "n/a", theme::MUTED, w));
            }
        }
        match &self.disk {
            Some(d) if d.total > 0 => {
                let f = d.used as f64 / d.total as f64;
                let right = format!(" {:>4}/{}", fmt::bytes(d.used), fmt::bytes(d.total));
                l.push(ui::meter("dsk ", Some(f), &right, theme::ramp_fg(f), w));
            }
            _ => l.push(ui::meter("dsk ", None, " n/a", theme::MUTED, w)),
        }

        // Processes fill whatever is left.
        l.push(self.proc_header(w));
        let rows = height.saturating_sub(l.len());
        self.scroll = ui::clamp_scroll(self.scroll, self.procs.len(), rows);
        for p in self.procs.iter().skip(self.scroll).take(rows) {
            l.push(self.proc_row(p, w));
        }
        l.truncate(height);
        l
    }
}
