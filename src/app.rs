//! Application state and the frame around the screens: a top bar with the
//! host and the clock, the current screen's body, and a bottom menu whose
//! current entry is highlighted.

use crate::config::{Action, Config};
use crate::screens::{info::Info, network::Network, system::System, usage::Usage, Screen};
use crate::{fmt, sys, theme, ui};
use crossterm::event::KeyEvent;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Redraw,
    Quit,
}

pub struct App {
    pub cfg: Config,
    screens: Vec<Box<dyn Screen>>,
    current: usize,
    pub asleep: bool,
    host: String,
    last_refresh: Option<Instant>,
}

impl App {
    pub fn new(cfg: Config, start: usize) -> App {
        let screens: Vec<Box<dyn Screen>> = vec![
            Box::new(Info::default()),
            Box::new(Network::default()),
            Box::new(Usage::default()),
            Box::new(System::new(cfg.bl_power_path.clone())),
        ];
        let current = start.min(screens.len() - 1);
        let host = sys::lan_name().unwrap_or_else(|| "pi".to_string());
        let mut app = App {
            cfg,
            screens,
            current,
            asleep: false,
            host,
            last_refresh: None,
        };
        app.screens[current].enter();
        app
    }

    pub fn interval(&self) -> Duration {
        if self.screens[self.current].fast() {
            self.cfg.refresh_usage
        } else {
            self.cfg.refresh_other
        }
    }

    pub fn refresh(&mut self, now: Instant) {
        self.screens[self.current].refresh(now);
        self.last_refresh = Some(now);
    }

    /// Collect the current screen's background work; true = redraw.
    pub fn poll(&mut self) -> bool {
        self.screens[self.current].poll()
    }

    /// The current screen has background work in flight.
    pub fn waiting(&self) -> bool {
        self.screens[self.current].waiting()
    }

    /// Time left until the next scheduled refresh.
    pub fn until_due(&self, now: Instant) -> Duration {
        match self.last_refresh {
            Some(t) => self.interval().saturating_sub(now.duration_since(t)),
            None => Duration::ZERO,
        }
    }

    /// Enter sleep: stop sampling and forget rate baselines.
    pub fn sleep(&mut self) {
        self.asleep = true;
        self.last_refresh = None;
        for s in &mut self.screens {
            s.drop_samples();
        }
    }

    pub fn wake(&mut self, now: Instant) {
        self.asleep = false;
        self.refresh(now);
    }

    fn switch(&mut self, to: usize, now: Instant) {
        self.current = to;
        self.screens[to].enter();
        self.refresh(now);
    }

    /// Record a key press on every screen, whether or not it is bound. The
    /// key log on the Info screen needs keys that arrive while another screen
    /// is current, so this goes to all of them.
    pub fn note_key(&mut self, key: &KeyEvent) {
        let action = self.cfg.action_for(key);
        for s in &mut self.screens {
            s.note_key(key, action);
        }
    }

    /// A key press: log it, then run whatever it is bound to. An unbound key
    /// still redraws, so the key log shows it straight away.
    pub fn on_key(&mut self, key: &KeyEvent, now: Instant) -> Outcome {
        self.note_key(key);
        match self.cfg.action_for(key) {
            Some(action) => self.handle(action, now),
            None => Outcome::Redraw,
        }
    }

    pub fn handle(&mut self, action: Action, now: Instant) -> Outcome {
        let n = self.screens.len();
        if action != Action::Quit && self.screens[self.current].capture(action, now) {
            return Outcome::Redraw;
        }
        match action {
            Action::Quit => return Outcome::Quit,
            Action::Prev => self.switch((self.current + n - 1) % n, now),
            Action::Next => self.switch((self.current + 1) % n, now),
            Action::Refresh => self.refresh(now),
            Action::Toggle => self.screens[self.current].toggle(),
            Action::Up => self.screens[self.current].scroll(-1),
            Action::Down => self.screens[self.current].scroll(1),
            Action::Wake => {}
        }
        Outcome::Redraw
    }

    /// `pibox.local               12:34:56`: the name to reach the box by,
    /// and the clock.
    fn top_bar(&self, width: usize) -> Line<'static> {
        let clock = fmt::now_local();
        let clock = clock[clock.len().saturating_sub(8)..].to_string();
        let host = fmt::ascii(&self.host, width.saturating_sub(clock.len() + 1));
        let gap = width.saturating_sub(host.chars().count() + clock.len());
        ui::fit(
            vec![
                Span::styled(host, theme::BRAND),
                Span::styled(" ".repeat(gap), Style::default()),
                Span::styled(clock, theme::STRONG),
            ],
            width,
            Style::default(),
        )
    }

    /// ` info net usage sys    k3 by cpu`, the current entry highlighted. The
    /// names share single spaces and the highlight takes the spaces on both
    /// sides of the current one: four screens and the widest hint fit in 32
    /// columns that way, with the double spacing they would not.
    fn menu(&self, width: usize) -> Line<'static> {
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(self.screens.len() * 2 + 3);
        let mut used = 0usize;
        let n = self.screens.len();
        for (i, s) in self.screens.iter().enumerate() {
            let on = i == self.current;
            // The leading space, highlighted if either neighbour is current.
            let lead_on = on || (i > 0 && i - 1 == self.current);
            spans.push(Span::styled(
                " ",
                if lead_on {
                    theme::MENU_ON
                } else {
                    theme::MENU_OFF
                },
            ));
            let name = s.name().to_string();
            used += 1 + name.chars().count();
            spans.push(Span::styled(
                name,
                if on { theme::MENU_ON } else { theme::MENU_OFF },
            ));
        }
        let tail_on = self.current == n - 1;
        spans.push(Span::styled(
            " ",
            if tail_on {
                theme::MENU_ON
            } else {
                theme::MENU_OFF
            },
        ));
        used += 1;
        let hint = match self.screens[self.current].toggle_hint() {
            Some(h) => format!("k3 {} ", h),
            None => String::new(),
        };
        let gap = width.saturating_sub(used + hint.chars().count());
        spans.push(Span::styled(" ".repeat(gap), Style::default()));
        spans.push(Span::styled(hint, theme::MENU_HINT));
        ui::fit(spans, width, Style::default())
    }

    /// Top bar, body and menu: exactly `height` lines of `width` columns.
    pub fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let mut lines = Vec::with_capacity(height);
        if height == 0 || width == 0 {
            return lines;
        }
        lines.push(self.top_bar(width));
        // The menu only earns its row once there is a body to label.
        let menu = height >= 3;
        let body = height - 1 - usize::from(menu);
        if body > 0 {
            lines.extend(self.screens[self.current].render(width, body));
        }
        // A screen may hand back fewer lines than it was given.
        while lines.len() < height - usize::from(menu) {
            lines.push(ui::blank(width));
        }
        if menu {
            lines.push(self.menu(width));
        }
        lines.truncate(height);
        lines
    }

    /// The same frame as plain text, for the tests.
    #[cfg(test)]
    pub fn render_text(&mut self, width: usize, height: usize) -> Vec<String> {
        self.render(width, height).iter().map(ui::to_text).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_wraps_and_renders_within_bounds() {
        let mut app = App::new(Config::default(), 0);
        let now = Instant::now();
        app.refresh(now);
        let lines = app.render_text(32, 21);
        assert_eq!(lines.len(), 21);
        // The machine's own name: "pibox.local" from the fake data on a Mac,
        // the runner's hostname in CI.
        let host = format!("{} ", fmt::ascii(&app.host, 32 - 9));
        assert!(lines[0].starts_with(&host), "{:?}", lines[0]);
        assert!(
            lines
                .iter()
                .all(|l| l.chars().count() == 32 && l.is_ascii()),
            "{lines:#?}"
        );
        assert!(lines[20].starts_with(" info net usage sys"));

        assert_eq!(app.handle(Action::Prev, now), Outcome::Redraw);
        assert!(app.render_text(32, 21)[20].trim_end().ends_with("sys"));
        app.handle(Action::Next, now);
        app.handle(Action::Next, now);
        assert!(app.render_text(32, 21)[20].contains("k3 rates"));
        assert_eq!(app.handle(Action::Quit, now), Outcome::Quit);
    }

    #[test]
    fn menu_marks_the_current_screen() {
        let mut app = App::new(Config::default(), 2);
        app.refresh(Instant::now());
        let menu = app.menu(32);
        let on: String = menu
            .iter()
            .filter(|s| s.style == theme::MENU_ON)
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(on, " usage ");
    }

    #[test]
    fn tiny_sizes_do_not_panic() {
        let mut app = App::new(Config::default(), 2);
        app.refresh(Instant::now());
        for (w, h) in [(0, 0), (1, 1), (5, 2), (32, 1), (32, 3), (80, 50), (10, 21)] {
            let lines = app.render_text(w, h);
            assert!(lines.len() <= h);
            assert!(
                lines.iter().all(|l| l.chars().count() == w),
                "{w}x{h}: {lines:#?}"
            );
        }
    }

    #[test]
    fn sleep_drops_and_wake_refreshes() {
        let mut app = App::new(Config::default(), 2);
        let t0 = Instant::now();
        app.refresh(t0);
        assert!(app.until_due(t0) > Duration::ZERO);
        app.sleep();
        assert!(app.asleep);
        assert_eq!(app.until_due(t0), Duration::ZERO);
        app.wake(t0 + Duration::from_secs(1));
        assert!(!app.asleep);
        assert_eq!(app.interval(), Duration::from_secs(1));
        app.handle(Action::Next, t0);
        assert_eq!(app.interval(), Duration::from_secs(5));
    }
}
