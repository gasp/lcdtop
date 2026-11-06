//! Application state: which screen is shown, refresh timing, sleep/wake.

use crate::config::{Action, Config};
use crate::screens::{info::Info, network::Network, usage::Usage, Screen};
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
    last_refresh: Option<Instant>,
}

impl App {
    pub fn new(cfg: Config, start: usize) -> App {
        let screens: Vec<Box<dyn Screen>> =
            vec![Box::new(Info::default()), Box::new(Network::default()), Box::new(Usage::default())];
        let current = start.min(screens.len() - 1);
        let mut app = App { cfg, screens, current, asleep: false, last_refresh: None };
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

    pub fn handle(&mut self, action: Action, now: Instant) -> Outcome {
        let n = self.screens.len();
        match action {
            Action::Quit => return Outcome::Quit,
            Action::Prev => self.switch((self.current + n - 1) % n, now),
            Action::Next => self.switch((self.current + 1) % n, now),
            Action::Refresh => self.refresh(now),
            Action::Toggle => self.screens[self.current].toggle(),
            Action::Up => self.screens[self.current].scroll(-1),
            Action::Down => self.screens[self.current].scroll(1),
        }
        Outcome::Redraw
    }

    /// Header plus body, at most `height` lines of at most `width` columns.
    pub fn render(&mut self, width: usize, height: usize) -> Vec<String> {
        let mut lines = Vec::with_capacity(height);
        if height == 0 || width == 0 {
            return lines;
        }
        let pos = format!("{}/{}", self.current + 1, self.screens.len());
        let name = self.screens[self.current].name();
        let header = if width > pos.len() + 1 {
            format!("{:<w$}{}", name, pos, w = width - pos.len())
        } else {
            name.to_string()
        };
        lines.push(crate::fmt::ascii(&header, width));
        lines.extend(self.screens[self.current].render(width, height - 1));
        lines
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
        let lines = app.render(32, 21);
        assert_eq!(lines[0], "Info                         1/3");
        assert!(lines.len() <= 21);
        assert!(lines.iter().all(|l| l.len() <= 32 && l.is_ascii()));

        assert_eq!(app.handle(Action::Prev, now), Outcome::Redraw);
        assert!(app.render(32, 21)[0].starts_with("Usage"));
        assert!(app.render(32, 21)[0].ends_with("3/3"));
        app.handle(Action::Next, now);
        assert!(app.render(32, 21)[0].starts_with("Info"));
        app.handle(Action::Next, now);
        assert!(app.render(32, 21)[0].starts_with("Network"));
        assert_eq!(app.handle(Action::Quit, now), Outcome::Quit);
    }

    #[test]
    fn tiny_sizes_do_not_panic() {
        let mut app = App::new(Config::default(), 2);
        app.refresh(Instant::now());
        for (w, h) in [(0, 0), (1, 1), (5, 2), (32, 1), (80, 50), (10, 21)] {
            let lines = app.render(w, h);
            assert!(lines.len() <= h);
            assert!(lines.iter().all(|l| l.len() <= w));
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
