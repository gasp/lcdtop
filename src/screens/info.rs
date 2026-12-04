//! Screen 1: identity and health, plus a key log.
//!
//! The hat buttons reach the app as ordinary keyboard keys (`gpio-key`
//! overlays), so when a button does nothing the question is always the same:
//! did a key arrive at all, and which one? The log answers both. It is on by
//! default and KEY3 hides it.

use super::Screen;
use crate::config::{describe_key, Action};
use crate::{fmt, sys, theme, ui};
use crossterm::event::KeyEvent;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::Instant;

/// The meters run from cold/idle to the point where the Pi starts complaining.
const TEMP_MAX: f64 = 85.0;
/// Key presses kept. More than fits on the panel, so scrolling reaches them.
const LOG_LEN: usize = 12;

/// One entry of the key log; repeats of the same key collapse into `count`.
struct KeyHit {
    desc: String,
    action: Option<&'static str>,
    count: u32,
}

pub struct Info {
    host: Option<String>,
    model: Option<String>,
    os: Option<String>,
    kernel: Option<String>,
    uptime: Option<f64>,
    load: Option<(f64, f64, f64)>,
    cores: usize,
    temp_mc: Option<i64>,
    undervolt: Option<bool>,
    throttled: Option<u32>,
    /// Newest first.
    keys: Vec<KeyHit>,
    pressed: u32,
    show_keys: bool,
    scroll: usize,
}

impl Default for Info {
    fn default() -> Self {
        Info {
            host: None,
            model: None,
            os: None,
            kernel: None,
            uptime: None,
            load: None,
            cores: 0,
            temp_mc: None,
            undervolt: None,
            throttled: None,
            keys: Vec::new(),
            pressed: 0,
            show_keys: true,
            scroll: 0,
        }
    }
}

fn or_na(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("n/a")
}

impl Info {
    fn key_lines(&self, width: usize, rows: usize) -> Vec<Line<'static>> {
        let mut l = Vec::with_capacity(rows + 1);
        l.push(ui::section("keys", &format!("{} pressed", self.pressed), width));
        if rows == 0 {
            return l;
        }
        if self.keys.is_empty() {
            l.push(ui::text("press a hat button", theme::MUTED, width));
            return l;
        }
        let count_w = 4.min(width);
        let key_w = 10.min(width - count_w);
        let act_w = width - key_w - count_w;
        for hit in self.keys.iter().take(rows) {
            let (act, style) = match hit.action {
                Some(a) => (a.to_string(), theme::OK),
                None => ("unbound".to_string(), theme::WARN),
            };
            let count = if hit.count > 1 { format!("x{}", hit.count) } else { String::new() };
            l.push(ui::fit(
                vec![
                    Span::styled(
                        format!("{:<w$}", fmt::ascii(&hit.desc, key_w), w = key_w),
                        theme::STRONG,
                    ),
                    Span::styled(format!("{:<w$}", fmt::ascii(&act, act_w), w = act_w), style),
                    Span::styled(format!("{:>w$}", count, w = count_w), theme::MUTED),
                ],
                width,
                Style::default(),
            ));
        }
        l
    }
}

impl Screen for Info {
    fn name(&self) -> &'static str {
        "info"
    }

    fn toggle_hint(&self) -> Option<&'static str> {
        Some(if self.show_keys { "keys" } else { "no keys" })
    }

    fn note_key(&mut self, key: &KeyEvent, action: Option<Action>) {
        self.pressed = self.pressed.saturating_add(1);
        let desc = describe_key(key);
        let action = action.map(Action::name);
        match self.keys.first_mut() {
            Some(top) if top.desc == desc && top.action == action => {
                top.count = top.count.saturating_add(1);
            }
            _ => {
                self.keys.insert(0, KeyHit { desc, action, count: 1 });
                self.keys.truncate(LOG_LEN);
            }
        }
    }

    fn toggle(&mut self) {
        self.show_keys = !self.show_keys;
        self.scroll = 0;
    }

    fn refresh(&mut self, _now: Instant) {
        if self.host.is_none() {
            // Static for the life of the process; read once.
            self.host = sys::hostname();
            self.model = sys::model();
            self.os = sys::os_name();
            self.kernel = sys::kernel();
            self.cores = sys::cpu_count();
        }
        self.uptime = sys::uptime_secs();
        self.load = sys::loadavg();
        self.temp_mc = sys::cpu_temp_millic();
        self.undervolt = sys::undervoltage_now();
        self.throttled = sys::throttled();
    }

    fn scroll(&mut self, delta: i32) {
        self.scroll = (self.scroll as i64 + delta as i64).max(0) as usize;
    }

    fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let w = width;
        let label_w = 7.min(w);
        let mut l: Vec<Line<'static>> = Vec::with_capacity(20);

        l.push(ui::section("system", concat!("v", env!("CARGO_PKG_VERSION")), w));
        l.push(ui::kv("host", label_w, or_na(&self.host), theme::STRONG, w));
        l.push(ui::kv("model", label_w, or_na(&self.model), theme::VALUE, w));
        l.push(ui::kv("os", label_w, or_na(&self.os), theme::VALUE, w));
        l.push(ui::kv("kernel", label_w, or_na(&self.kernel), theme::VALUE, w));
        let date = fmt::now_local();
        l.push(ui::kv("date", label_w, &date[..date.len().min(10)], theme::VALUE, w));
        l.push(ui::kv(
            "up",
            label_w,
            &match self.uptime {
                Some(s) => fmt::uptime(s as u64),
                None => "n/a".into(),
            },
            theme::VALUE,
            w,
        ));

        l.push(ui::section("health", "", w));
        match self.temp_mc {
            Some(mc) => {
                let c = mc as f64 / 1000.0;
                let f = c / TEMP_MAX;
                l.push(ui::meter("temp ", Some(f), &format!("{:>5.1}C", c), theme::ramp_fg(f), w));
            }
            None => l.push(ui::meter("temp ", None, "  n/a", theme::MUTED, w)),
        }
        match self.load {
            Some((a, b, c)) => {
                let f = a / self.cores.max(1) as f64;
                l.push(ui::meter("load ", Some(f), &format!("{:>5.2}", a), theme::ramp_fg(f), w));
                l.push(ui::kv("", 5, &format!("{:.2} 5m  {:.2} 15m", b, c), theme::MUTED, w));
            }
            None => l.push(ui::meter("load ", None, "  n/a", theme::MUTED, w)),
        }
        let (volt, volt_style) = match self.undervolt {
            Some(true) => ("UNDERVOLTAGE", theme::BAD),
            Some(false) => ("ok", theme::OK),
            None => ("n/a", theme::MUTED),
        };
        l.push(ui::kv("volt", label_w, volt, volt_style, w));
        let (thr, thr_style) = match self.throttled {
            Some(0) => ("none".to_string(), theme::OK),
            Some(bits) => (crate::parse::describe_throttled(bits), theme::WARN),
            None => ("n/a".to_string(), theme::MUTED),
        };
        l.push(ui::kv("thr", label_w, &thr, thr_style, w));

        if self.show_keys && w > 6 {
            // Whatever is left after the fixed part, so the log grows into a
            // taller terminal instead of being cut off on the panel.
            let rows = height.saturating_sub(l.len() + 1);
            l.extend(self.key_lines(w, rows));
        }

        self.scroll = ui::clamp_scroll(self.scroll, l.len(), height);
        ui::window(l, self.scroll, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    fn ev(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn text(info: &mut Info) -> Vec<String> {
        info.render(32, 19).iter().map(ui::to_text).collect()
    }

    #[test]
    fn key_log_collapses_repeats_and_marks_unbound() {
        let mut info = Info::default();
        info.refresh(Instant::now());
        info.note_key(&ev(KeyCode::F(13)), Some(Action::Next));
        info.note_key(&ev(KeyCode::F(13)), Some(Action::Next));
        info.note_key(&ev(KeyCode::Char('z')), None);
        let t = text(&mut info);
        assert!(t.iter().any(|l| l.contains("3 pressed")), "{t:#?}");
        // newest first: the unbound key, then the two F13 presses collapsed
        assert!(t.iter().any(|l| l.starts_with('z') && l.contains("unbound")), "{t:#?}");
        assert!(t.iter().any(|l| l.starts_with("F13") && l.contains("next") && l.ends_with("x2")), "{t:#?}");

        info.toggle();
        let t = text(&mut info);
        assert!(!t.iter().any(|l| l.contains("pressed")), "{t:#?}");
        assert_eq!(info.toggle_hint(), Some("no keys"));
    }

    #[test]
    fn key_log_is_bounded() {
        let mut info = Info::default();
        for i in 0..40u8 {
            info.note_key(&ev(KeyCode::Char((b'a' + i % 26) as char)), None);
        }
        assert_eq!(info.keys.len(), LOG_LEN);
        assert_eq!(info.pressed, 40);
    }
}
