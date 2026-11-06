//! The three screens. Each one samples its own data and renders plain ASCII
//! lines; the app adds the header and hands the lines to the terminal.

use std::time::Instant;

pub mod info;
pub mod network;
pub mod usage;

pub trait Screen {
    fn name(&self) -> &'static str;
    /// The screen became current: one-off work such as fetching the SSID.
    fn enter(&mut self) {}
    /// Sample fresh data. `now` is the sampling instant for rate computations.
    fn refresh(&mut self, now: Instant);
    /// Forget rate samples (the panel went to sleep).
    fn drop_samples(&mut self) {}
    /// KEY3.
    fn toggle(&mut self) {}
    /// Joystick UP/DOWN.
    fn scroll(&mut self, _delta: i32) {}
    /// Body lines, at most `height`, each at most `width` columns.
    fn render(&mut self, width: usize, height: usize) -> Vec<String>;
    /// Whether this screen wants the fast (1 s) refresh.
    fn fast(&self) -> bool {
        false
    }
}

/// Clamp `scroll` so that a window of `height` rows over `len` lines stays in range.
pub fn clamp_scroll(scroll: usize, len: usize, height: usize) -> usize {
    scroll.min(len.saturating_sub(height))
}

/// Apply a scroll window and width limit to a list of lines.
pub fn window(lines: &[String], scroll: usize, width: usize, height: usize) -> Vec<String> {
    lines.iter().skip(scroll).take(height).map(|l| crate::fmt::ascii(l, width)).collect()
}
