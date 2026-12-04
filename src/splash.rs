//! The startup frame. Something has to be on the panel straight away: the
//! first `/proc` sweep plus the second sample the CPU percentages need takes
//! long enough on a Pi 2B to read as a blank screen. `deploy/lcdtop-run`
//! paints the same thing in the shell before the binary is even loaded, so the
//! two hand over without a gap.

use crate::theme;
use crate::ui;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Rows the centred block occupies.
pub const ROWS: usize = 5;

const FILL: Style = Style::new().bg(Color::Cyan);

fn centred(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    let pad = width.saturating_sub(used) / 2;
    let mut out = vec![Span::raw(" ".repeat(pad))];
    out.extend(spans);
    ui::fit(out, width, Style::default())
}

fn progress(frac: f64, width: usize) -> Line<'static> {
    let inner = width.saturating_sub(10).clamp(0, 24);
    let filled = (frac.clamp(0.0, 1.0) * inner as f64).round() as usize;
    let spans = vec![
        Span::styled("[", theme::FRAME),
        Span::styled(" ".repeat(filled), FILL),
        Span::styled(" ".repeat(inner - filled), theme::TROUGH),
        Span::styled("]", theme::FRAME),
    ];
    centred(spans, width)
}

/// The whole frame, vertically centred, with the bar at `frac` of full.
pub fn frame(width: usize, height: usize, frac: f64) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(height);
    if width == 0 || height == 0 {
        return lines;
    }
    let top = height.saturating_sub(ROWS) / 2;
    for _ in 0..top {
        lines.push(ui::blank(width));
    }
    let title = Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD);
    lines.push(centred(vec![Span::styled(env!("CARGO_PKG_NAME"), title)], width));
    lines.push(centred(
        vec![Span::styled(concat!("v", env!("CARGO_PKG_VERSION")), theme::MUTED)],
        width,
    ));
    lines.push(ui::blank(width));
    lines.push(progress(frac, width));
    lines.push(centred(vec![Span::styled("loading", theme::MUTED)], width));
    lines.truncate(height);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_fits_the_panel() {
        for (w, h) in [(0, 0), (1, 1), (32, 21), (32, 4), (80, 24)] {
            let lines = frame(w, h, 0.5);
            assert!(lines.len() <= h);
            assert!(lines.iter().all(|l| {
                let n: usize = l.iter().map(|s| s.content.chars().count()).sum();
                n == 0 || n == w
            }));
        }
    }

    #[test]
    fn progress_grows() {
        let empty: usize = progress(0.0, 32)
            .iter()
            .filter(|s| s.style == FILL)
            .map(|s| s.content.chars().count())
            .sum();
        let full: usize = progress(1.0, 32)
            .iter()
            .filter(|s| s.style == FILL)
            .map(|s| s.content.chars().count())
            .sum();
        assert_eq!(empty, 0);
        assert_eq!(full, 22);
    }
}
