//! Line builders shared by the screens: section bands, meters, column graphs
//! and key/value rows. Every builder returns a line that is exactly `width`
//! cells wide, so background colours reach the edge of the panel.

use crate::fmt;
use crate::theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// Truncate `spans` to `width` cells, then pad the rest with `fill`.
pub fn fit(spans: Vec<Span<'static>>, width: usize, fill: Style) -> Line<'static> {
    let mut out: Vec<Span<'static>> = Vec::with_capacity(spans.len() + 1);
    let mut used = 0usize;
    for s in spans {
        if used >= width {
            break;
        }
        let n = s.content.chars().count();
        if used + n <= width {
            used += n;
            out.push(s);
        } else {
            let take = width - used;
            let cut: String = s.content.chars().take(take).collect();
            used = width;
            out.push(Span::styled(cut, s.style));
        }
    }
    if used < width {
        out.push(Span::styled(" ".repeat(width - used), fill));
    }
    Line::from(out)
}

/// A blank row, still `width` cells wide so it clears the row behind it.
pub fn blank(width: usize) -> Line<'static> {
    fit(Vec::new(), width, Style::default())
}

/// One styled string, padded to the full width.
pub fn text(s: &str, style: Style, width: usize) -> Line<'static> {
    fit(vec![Span::styled(fmt::ascii(s, width), style)], width, Style::default())
}

/// A full-width band: title on the left, an optional value on the right.
pub fn section(title: &str, right: &str, width: usize) -> Line<'static> {
    let left = format!(" {}", fmt::ascii(title, width));
    let right = if right.is_empty() { String::new() } else { format!("{} ", fmt::ascii(right, width)) };
    let gap = width.saturating_sub(left.chars().count() + right.chars().count());
    fit(
        vec![
            Span::styled(left, theme::SECTION_TITLE),
            Span::styled(" ".repeat(gap), theme::SECTION),
            Span::styled(right, theme::SECTION),
        ],
        width,
        theme::SECTION,
    )
}

/// `label  value`, the label padded to `label_w`.
pub fn kv(label: &str, label_w: usize, value: &str, style: Style, width: usize) -> Line<'static> {
    fit(
        vec![
            Span::styled(format!("{:<w$}", fmt::ascii(label, label_w), w = label_w), theme::LABEL),
            Span::styled(fmt::ascii(value, width), style),
        ],
        width,
        Style::default(),
    )
}

/// The cells of a bar: filled ones carry the ramp colour of their own position,
/// so a long bar runs green to red exactly as btop's do. Solid colour needs no
/// glyph, which is what makes this work in a 4x6 font with no block characters.
pub fn bar_spans(frac: Option<f64>, width: usize) -> Vec<Span<'static>> {
    let filled = match frac {
        Some(f) => ((f.clamp(0.0, 1.0)) * width as f64).round() as usize,
        None => 0,
    };
    let mut spans: Vec<Span<'static>> = Vec::with_capacity(4);
    let mut run_style: Option<Style> = None;
    let mut run_len = 0usize;
    for i in 0..width {
        let style = if i < filled {
            theme::ramp_bg((i as f64 + 0.5) / width as f64)
        } else {
            theme::TROUGH
        };
        if run_style == Some(style) {
            run_len += 1;
        } else {
            if let Some(s) = run_style {
                spans.push(Span::styled(" ".repeat(run_len), s));
            }
            run_style = Some(style);
            run_len = 1;
        }
    }
    if let Some(s) = run_style {
        spans.push(Span::styled(" ".repeat(run_len), s));
    }
    spans
}

/// `label [=====    ] right`. `label` and `right` are taken as written, so the
/// caller controls their padding; the bar takes whatever is left.
pub fn meter(
    label: &str,
    frac: Option<f64>,
    right: &str,
    right_style: Style,
    width: usize,
) -> Line<'static> {
    let label = fmt::ascii(label, width);
    let right = fmt::ascii(right, width);
    let bar_w = width.saturating_sub(label.chars().count() + right.chars().count() + 2);
    let mut spans = vec![
        Span::styled(label, theme::LABEL),
        Span::styled("[", theme::FRAME),
    ];
    spans.extend(bar_spans(frac, bar_w));
    spans.push(Span::styled("]", theme::FRAME));
    spans.push(Span::styled(right, right_style));
    fit(spans, width, Style::default())
}

/// A bare bar with no label or value, for a full-width total.
pub fn bar(frac: Option<f64>, width: usize) -> Line<'static> {
    meter("", frac, "", Style::default(), width)
}

/// A bottom-anchored column graph of `values` (oldest first). The newest
/// sample sits at the right edge and each column is coloured by its own value.
pub fn graph(values: &[f64], width: usize, height: usize) -> Vec<Line<'static>> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    // Right-align: the last `width` samples, blank-padded on the left.
    let shown = values.len().min(width);
    let pad = width - shown;
    let tail = &values[values.len() - shown..];

    let mut rows = Vec::with_capacity(height);
    for r in 0..height {
        // Row 0 is the top, so it is filled only by the tallest columns.
        let threshold = (height - r) as f64;
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(8);
        let mut run_style: Option<Style> = None;
        let mut run_len = 0usize;
        for c in 0..width {
            let style = if c < pad {
                theme::TROUGH
            } else {
                let v = tail[c - pad].clamp(0.0, 1.0);
                // A non-zero sample always lights the bottom row.
                let cells = (v * height as f64).ceil().max(if v > 0.0 { 1.0 } else { 0.0 });
                if cells >= threshold {
                    theme::ramp_bg(v)
                } else {
                    theme::TROUGH
                }
            };
            if run_style == Some(style) {
                run_len += 1;
            } else {
                if let Some(s) = run_style {
                    spans.push(Span::styled(" ".repeat(run_len), s));
                }
                run_style = Some(style);
                run_len = 1;
            }
        }
        if let Some(s) = run_style {
            spans.push(Span::styled(" ".repeat(run_len), s));
        }
        rows.push(fit(spans, width, theme::TROUGH));
    }
    rows
}

/// Clamp `scroll` so that a window of `height` rows over `len` lines stays in range.
pub fn clamp_scroll(scroll: usize, len: usize, height: usize) -> usize {
    scroll.min(len.saturating_sub(height))
}

/// Apply a scroll window to a list of lines.
pub fn window(lines: Vec<Line<'static>>, scroll: usize, height: usize) -> Vec<Line<'static>> {
    lines.into_iter().skip(scroll).take(height).collect()
}

/// The plain text of a line, for `--once` and the tests.
pub fn to_text(line: &Line<'static>) -> String {
    line.iter().map(|s| s.content.as_ref()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(line: &Line<'static>) -> usize {
        line.iter().map(|s| s.content.chars().count()).sum()
    }

    #[test]
    fn builders_are_exactly_width_wide() {
        for width in [0usize, 1, 7, 32, 80] {
            assert_eq!(w(&section("cpu", "100%", width)), width);
            assert_eq!(w(&meter("mem ", Some(0.5), " 50%", theme::VALUE, width)), width);
            assert_eq!(w(&meter("mem ", None, " n/a", theme::VALUE, width)), width);
            assert_eq!(w(&kv("host", 7, "pibox", theme::VALUE, width)), width);
            assert_eq!(w(&text("a very long line indeed, truncated", theme::VALUE, width)), width);
            for row in graph(&[0.1, 0.9, 0.5], width, 3) {
                assert_eq!(w(&row), width);
            }
        }
    }

    #[test]
    fn meter_fills_in_proportion() {
        // 4 label + 1 bracket + 20 bar + 1 bracket + 4 value.
        let m = meter("cpu ", Some(0.25), " 25%", theme::VALUE, 30);
        assert_eq!(to_text(&m), "cpu [                    ] 25%");
        let filled: usize = m
            .iter()
            .filter(|s| s.style != theme::TROUGH && s.style.bg.is_some())
            .map(|s| s.content.chars().count())
            .sum();
        assert_eq!(filled, 5);
        assert_eq!(to_text(&meter("cpu ", None, " n/a", theme::VALUE, 30)).trim_end(), "cpu [                    ] n/a");
    }

    #[test]
    fn graph_lights_the_bottom_row_for_small_values() {
        let rows = graph(&[0.01], 1, 4);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[3].iter().next().unwrap().style, theme::ramp_bg(0.01));
        assert_eq!(rows[0].iter().next().unwrap().style, theme::TROUGH);
    }

    #[test]
    fn graph_right_aligns_and_pads() {
        let rows = graph(&[1.0], 4, 1);
        let spans: Vec<_> = rows[0].iter().collect();
        assert_eq!(spans[0].content.as_ref(), "   ");
        assert_eq!(spans[0].style, theme::TROUGH);
        assert_eq!(spans[1].content.as_ref(), " ");
        assert_eq!(spans[1].style, theme::ramp_bg(1.0));
    }
}
