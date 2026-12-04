//! The three screens. Each one samples its own data and builds styled lines;
//! the app frames them with the top bar and the bottom menu.

use crate::config::Action;
use crossterm::event::KeyEvent;
use ratatui::text::Line;
use std::time::Instant;

pub mod info;
pub mod network;
pub mod usage;

pub trait Screen {
    /// Label in the bottom menu.
    fn name(&self) -> &'static str;
    /// What KEY3 does here, shown at the right of the menu. None = nothing.
    fn toggle_hint(&self) -> Option<&'static str> {
        None
    }
    /// The screen became current: one-off work such as fetching the SSID.
    fn enter(&mut self) {}
    /// Sample fresh data. `now` is the sampling instant for rate computations.
    fn refresh(&mut self, now: Instant);
    /// Forget rate samples (the panel went to sleep).
    fn drop_samples(&mut self) {}
    /// Every key press, bound or not, with the action it resolved to. Feeds
    /// the key log on the Info screen: the hat buttons arrive as ordinary
    /// keyboard keys, so this is how you find out what one of them sends.
    fn note_key(&mut self, _key: &KeyEvent, _action: Option<Action>) {}
    /// KEY3.
    fn toggle(&mut self) {}
    /// Joystick UP/DOWN.
    fn scroll(&mut self, _delta: i32) {}
    /// Body lines, at most `height`, each exactly `width` columns.
    fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>>;
    /// Whether this screen wants the fast (1 s) refresh.
    fn fast(&self) -> bool {
        false
    }
}
