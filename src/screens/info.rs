//! Screen 1: identity, clock, uptime, load, temperature, throttling, version.

use super::{clamp_scroll, window, Screen};
use crate::{fmt, sys};
use std::time::Instant;

#[derive(Default)]
pub struct Info {
    lines: Vec<String>,
    scroll: usize,
}

fn or_na(v: Option<String>) -> String {
    v.unwrap_or_else(|| "n/a".to_string())
}

impl Screen for Info {
    fn name(&self) -> &'static str {
        "Info"
    }

    fn refresh(&mut self, _now: Instant) {
        let mut l = Vec::with_capacity(16);
        l.push(or_na(sys::hostname()));
        l.push(or_na(sys::model()));
        l.push(or_na(sys::os_name()));
        l.push(or_na(sys::kernel()));
        l.push(String::new());
        let now = fmt::now_local();
        l.push(now[..now.len().min(16)].to_string());
        l.push(match sys::uptime_secs() {
            Some(s) => format!("up {}", fmt::uptime(s as u64)),
            None => "up n/a".into(),
        });
        l.push(match sys::loadavg() {
            Some((a, b, c)) => format!("load {:.2} {:.2} {:.2}", a, b, c),
            None => "load n/a".into(),
        });
        l.push(String::new());
        let temp = match sys::cpu_temp_millic() {
            Some(mc) => format!("{:.1}C", mc as f64 / 1000.0),
            None => "n/a".into(),
        };
        let uv = match sys::undervoltage_now() {
            Some(true) => "  UNDERVOLT",
            Some(false) => "  volt ok",
            None => "",
        };
        l.push(format!("temp {}{}", temp, uv));
        l.push(match sys::throttled() {
            Some(bits) => format!("thr {}", crate::parse::describe_throttled(bits)),
            None => "thr n/a".into(),
        });
        l.push(String::new());
        l.push(format!("{} v{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")));
        self.lines = l;
    }

    fn scroll(&mut self, delta: i32) {
        self.scroll = (self.scroll as i64 + delta as i64).max(0) as usize;
    }

    fn render(&mut self, width: usize, height: usize) -> Vec<String> {
        self.scroll = clamp_scroll(self.scroll, self.lines.len(), height);
        window(&self.lines, self.scroll, width, height)
    }
}
