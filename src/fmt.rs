//! Small text formatting helpers for a 32-column ASCII display.

/// Human-readable byte count, at most 4 characters: `999`, `9.9K`, `23K`, `1.2G`.
pub fn bytes(n: u64) -> String {
    const UNITS: [char; 6] = ['K', 'M', 'G', 'T', 'P', 'E'];
    if n < 1000 {
        return n.to_string();
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = 0;
    while v >= 999.5 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 9.95 {
        format!("{:.1}{}", v, UNITS[unit])
    } else {
        format!("{:.0}{}", v, UNITS[unit])
    }
}

/// Bytes per second, e.g. `12K/s`.
pub fn rate(bps: u64) -> String {
    format!("{}/s", bytes(bps))
}

/// Uptime as `3d 04:12`.
pub fn uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let mins = (secs % 3600) / 60;
    format!("{}d {:02}:{:02}", days, hours, mins)
}

/// Percentage with one decimal, at most 5 characters (`100.0` -> `100`).
pub fn pct1(p: f64) -> String {
    if p >= 99.95 {
        format!("{:.0}", p)
    } else {
        format!("{:.1}", p)
    }
}

/// Replace anything outside printable ASCII with `?` and trim to `width` columns.
pub fn ascii(s: &str, width: usize) -> String {
    s.chars()
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .take(width)
        .collect()
}

/// Local date and time as `2026-11-06 18:30:12`, via libc so no extra crate is needed.
/// Word-wrap `s` into lines of at most `width` columns (ASCII only). A word
/// longer than a line is cut across lines rather than overflowing.
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    if width == 0 {
        return out;
    }
    let mut line = String::new();
    for word in ascii(s, usize::MAX).split_whitespace() {
        let mut word = word.to_string();
        loop {
            let need = if line.is_empty() {
                word.len()
            } else {
                line.len() + 1 + word.len()
            };
            if need <= width {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&word);
                break;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
                continue;
            }
            // A lone word wider than the line: hard-cut it.
            let rest = word.split_off(width);
            out.push(word);
            word = rest;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

pub fn now_local() -> String {
    // SAFETY: plain libc calls with properly sized, zero-initialised buffers.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return "n/a".to_string();
        }
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_on_words_and_cuts_long_ones() {
        assert_eq!(
            wrap("shuts the pi down now", 10),
            vec!["shuts the", "pi down", "now"]
        );
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("  ", 4), Vec::<String>::new());
        assert!(wrap("x", 0).is_empty());
    }

    #[test]
    fn bytes_is_short() {
        assert_eq!(bytes(0), "0");
        assert_eq!(bytes(999), "999");
        assert_eq!(bytes(1024), "1.0K");
        assert_eq!(bytes(10 * 1024), "10K");
        assert_eq!(bytes(1023 * 1024), "1.0M");
        assert_eq!(bytes(921 * 1024 * 1024), "921M");
        assert_eq!(bytes(29_300_000_000), "27G");
        for n in [1u64, 1023, 1024, 999_999, 1 << 30, u64::MAX] {
            assert!(bytes(n).len() <= 4, "{} -> {}", n, bytes(n));
        }
    }

    #[test]
    fn uptime_format() {
        assert_eq!(uptime(0), "0d 00:00");
        assert_eq!(uptime(3 * 86_400 + 4 * 3600 + 12 * 60 + 59), "3d 04:12");
    }

    #[test]
    fn ascii_sanitises() {
        assert_eq!(ascii("caf\u{e9} \u{2588}x", 10), "caf? ?x");
        assert_eq!(ascii("abcdef", 3), "abc");
    }

    #[test]
    fn pct1_width() {
        assert_eq!(pct1(0.0), "0.0");
        assert_eq!(pct1(99.96), "100");
        assert_eq!(pct1(250.0), "250");
    }
}
