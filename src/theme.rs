//! The palette.
//!
//! The panel is a Linux framebuffer console seen through GNU screen, so the
//! usable set is the eight ANSI colours, BOLD for the bright foregrounds and
//! the eight ANSI backgrounds. There are no bright backgrounds and no dim, and
//! the 4x6 console font has no box-drawing or block glyphs: solid areas are
//! drawn as spaces carrying a background colour, which needs no glyph at all.

use ratatui::style::{Color, Modifier, Style};

const BOLD: Modifier = Modifier::BOLD;

/// App name in the top bar.
pub const BRAND: Style = Style::new().fg(Color::Cyan).add_modifier(BOLD);
/// Secondary text in the top bar and elsewhere.
pub const MUTED: Style = Style::new().fg(Color::DarkGray);
/// Row labels.
pub const LABEL: Style = Style::new().fg(Color::Cyan);
/// Ordinary values.
pub const VALUE: Style = Style::new().fg(Color::Gray);
/// Values worth reading first (clock, percentages, process names).
pub const STRONG: Style = Style::new().fg(Color::Gray).add_modifier(BOLD);
/// Brackets around a meter.
pub const FRAME: Style = Style::new().fg(Color::DarkGray);
/// Unfilled meter and graph cells.
pub const TROUGH: Style = Style::new().bg(Color::Black);

/// Section header band, and the title and right-hand value on it.
pub const SECTION: Style = Style::new().fg(Color::Gray).bg(Color::Blue);
pub const SECTION_TITLE: Style = Style::new()
    .fg(Color::Gray)
    .bg(Color::Blue)
    .add_modifier(BOLD);

/// Bottom menu: the current screen, the others, and the hint on the right.
pub const MENU_ON: Style = Style::new()
    .fg(Color::Black)
    .bg(Color::Cyan)
    .add_modifier(BOLD);
pub const MENU_OFF: Style = Style::new().fg(Color::Gray);
pub const MENU_HINT: Style = Style::new().fg(Color::DarkGray);

/// A confirmation that cannot be taken back (power off, network restart).
pub const DANGER: Style = Style::new()
    .fg(Color::Gray)
    .bg(Color::Red)
    .add_modifier(BOLD);
/// The highlighted entry of a list or of a no / yes choice. Not bold: on the
/// console bold black is dark grey, which hardly reads on cyan.
pub const SELECTED: Style = Style::new().fg(Color::Black).bg(Color::Cyan);

pub const OK: Style = Style::new().fg(Color::Green);
pub const WARN: Style = Style::new().fg(Color::Yellow).add_modifier(BOLD);
pub const BAD: Style = Style::new().fg(Color::Red).add_modifier(BOLD);

/// Green below 55 %, yellow up to 80 %, red above: the same ramp btop uses,
/// quantised to what eight colours allow.
pub fn ramp(t: f64) -> Color {
    // `!(t > _)` rather than `t <= _`, so a NaN lands on the quiet colour.
    if !(t > 0.55) {
        Color::Green
    } else if t < 0.8 {
        Color::Yellow
    } else {
        Color::Red
    }
}

/// Foreground style for a number that follows the same ramp as its bar.
pub fn ramp_fg(t: f64) -> Style {
    Style::new().fg(ramp(t)).add_modifier(BOLD)
}

/// Background style for one filled meter or graph cell.
pub fn ramp_bg(t: f64) -> Style {
    Style::new().bg(ramp(t))
}
