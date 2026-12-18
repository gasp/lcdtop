//! Optional `~/.lcdtop.toml`: refresh intervals, key bindings and paths.
//! A tiny hand-written parser for the flat TOML subset used here keeps the
//! binary small (no `toml`/`serde`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Prev,
    Next,
    Up,
    Down,
    Refresh,
    Toggle,
    /// Does nothing but redraw. `lcdctl` sends it to break a sleeping app's
    /// wait without side effects: `r` (refresh) is the select key on `sys`.
    Wake,
    Quit,
}

impl Action {
    const ALL: [(&'static str, Action); 8] = [
        ("prev", Action::Prev),
        ("next", Action::Next),
        ("up", Action::Up),
        ("down", Action::Down),
        ("refresh", Action::Refresh),
        ("action", Action::Toggle),
        ("wake", Action::Wake),
        ("quit", Action::Quit),
    ];

    fn from_name(s: &str) -> Option<Action> {
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, a)| *a)
    }

    /// The name this action goes by in the config, for the key log.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, a)| *a == self)
            .map(|(n, _)| *n)
            .unwrap_or("?")
    }
}

/// A key event as the key log shows it: `F13`, `C-c`, `Up`, `Space`, `k`.
/// Deliberately close to the spelling `Key::parse` accepts, so what the log
/// prints can be pasted straight into `[keys]` in the config.
pub fn describe_key(ev: &KeyEvent) -> String {
    let mut s = String::new();
    if ev.modifiers.contains(KeyModifiers::CONTROL) {
        s.push_str("Ctrl-");
    }
    if ev.modifiers.contains(KeyModifiers::ALT) {
        s.push_str("Alt-");
    }
    match ev.code {
        KeyCode::Char(' ') => s.push_str("Space"),
        KeyCode::Char(c) => s.push(c),
        KeyCode::F(n) => {
            s.push('F');
            s.push_str(&n.to_string());
        }
        other => s.push_str(&format!("{other:?}")),
    }
    s
}

/// A key as it may be written in the config: `F1`, `Left`, `Enter`, `q`, `Ctrl-c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
}

impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        let s = s.trim();
        let (ctrl, name) = match s.strip_prefix("Ctrl-").or_else(|| s.strip_prefix("ctrl-")) {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let code = match name {
            "Up" => KeyCode::Up,
            "Down" => KeyCode::Down,
            "Left" => KeyCode::Left,
            "Right" => KeyCode::Right,
            "Enter" => KeyCode::Enter,
            "Esc" => KeyCode::Esc,
            "Tab" => KeyCode::Tab,
            "Space" => KeyCode::Char(' '),
            "Backspace" => KeyCode::Backspace,
            "Home" => KeyCode::Home,
            "End" => KeyCode::End,
            "PageUp" => KeyCode::PageUp,
            "PageDown" => KeyCode::PageDown,
            _ => {
                if let Some(n) = name.strip_prefix('F') {
                    KeyCode::F(n.parse().ok()?)
                } else {
                    let mut chars = name.chars();
                    let c = chars.next()?;
                    if chars.next().is_some() {
                        return None;
                    }
                    KeyCode::Char(c)
                }
            }
        };
        Some(Key { code, ctrl })
    }

    pub fn matches(&self, ev: &KeyEvent) -> bool {
        let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
        ctrl == self.ctrl && ev.code == self.code
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub refresh_usage: Duration,
    pub refresh_other: Duration,
    pub sleep_poll: Duration,
    /// How long the startup frame stays up while the first two samples are
    /// taken. Zero skips it.
    pub splash: Duration,
    pub bl_power_path: String,
    /// Console tty to poke (`ESC [ 13 ]`) when a key arrives while blanked, so
    /// keys typed over ssh wake the panel like the hat buttons do. Empty = off.
    pub console_path: String,
    pub keys: Vec<(Key, Action)>,
}

impl Default for Config {
    fn default() -> Self {
        let k = |s: &str, a: Action| (Key::parse(s).expect("default key"), a);
        Config {
            refresh_usage: Duration::from_secs(1),
            refresh_other: Duration::from_secs(5),
            sleep_poll: Duration::from_secs(10),
            splash: Duration::from_millis(700),
            bl_power_path: crate::sys::BL_POWER_PATH.to_string(),
            console_path: crate::sys::CONSOLE_PATH.to_string(),
            keys: vec![
                // KEY1 cycles forward (KEY2 is unused: broken on this hat)
                k("F1", Action::Next),
                k("F13", Action::Next),
                // joystick left / right
                k("Left", Action::Prev),
                k("h", Action::Prev),
                k("Right", Action::Next),
                k("l", Action::Next),
                k("Tab", Action::Next),
                // KEY3
                k("F3", Action::Toggle),
                k("F15", Action::Toggle),
                k("t", Action::Toggle),
                // joystick press
                k("Enter", Action::Refresh),
                k("r", Action::Refresh),
                // joystick up / down
                k("Up", Action::Up),
                k("k", Action::Up),
                k("Down", Action::Down),
                k("j", Action::Down),
                // no-op, for scripts (lcdctl)
                k("w", Action::Wake),
                k("q", Action::Quit),
                k("Ctrl-c", Action::Quit),
            ],
        }
    }
}

impl Config {
    /// Default path: `$HOME/.lcdtop.toml`.
    pub fn default_path() -> Option<String> {
        std::env::var("HOME")
            .ok()
            .map(|h| format!("{h}/.lcdtop.toml"))
    }

    /// Load a file; missing or unreadable file gives the defaults. Returns the
    /// config and a list of warnings for lines that were not understood.
    pub fn load(path: &str) -> (Config, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text),
            Err(_) => (Config::default(), Vec::new()),
        }
    }

    pub fn action_for(&self, ev: &KeyEvent) -> Option<Action> {
        self.keys
            .iter()
            .find(|(k, _)| k.matches(ev))
            .map(|(_, a)| *a)
    }

    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut cfg = Config::default();
        let mut warnings = Vec::new();
        let mut section = String::new();
        let mut keys_set = false;
        for (n, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = s.trim().to_string();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                warnings.push(format!("line {}: expected key = value", n + 1));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match (section.as_str(), k) {
                ("refresh", "usage") => set_secs(&mut cfg.refresh_usage, v, &mut warnings, n),
                ("refresh", "other") => set_secs(&mut cfg.refresh_other, v, &mut warnings, n),
                ("refresh", "sleep_poll") => set_secs(&mut cfg.sleep_poll, v, &mut warnings, n),
                ("startup", "splash") => match v.parse::<f64>() {
                    Ok(s) if s >= 0.0 => cfg.splash = Duration::from_secs_f64(s),
                    _ => warnings.push(format!("line {}: expected seconds >= 0", n + 1)),
                },
                ("paths", "bl_power") => match parse_string(v) {
                    Some(s) => cfg.bl_power_path = s,
                    None => warnings.push(format!("line {}: expected a quoted string", n + 1)),
                },
                ("paths", "console") => match parse_string(v) {
                    Some(s) => cfg.console_path = s,
                    None => warnings.push(format!("line {}: expected a quoted string", n + 1)),
                },
                ("keys", name) => {
                    let Some(action) = Action::from_name(name) else {
                        warnings.push(format!("line {}: unknown action '{}'", n + 1, name));
                        continue;
                    };
                    let Some(list) = parse_string_list(v) else {
                        warnings.push(format!("line {}: expected [\"Key\", ...]", n + 1));
                        continue;
                    };
                    if !keys_set {
                        cfg.keys.clear();
                        keys_set = true;
                    }
                    for s in list {
                        match Key::parse(&s) {
                            Some(key) => cfg.keys.push((key, action)),
                            None => warnings.push(format!("line {}: unknown key '{}'", n + 1, s)),
                        }
                    }
                }
                _ => warnings.push(format!(
                    "line {}: unknown setting [{}] {}",
                    n + 1,
                    section,
                    k
                )),
            }
        }
        (cfg, warnings)
    }
}

fn set_secs(target: &mut Duration, v: &str, warnings: &mut Vec<String>, n: usize) {
    match v.parse::<f64>() {
        Ok(s) if s > 0.0 => *target = Duration::from_secs_f64(s),
        _ => warnings.push(format!("line {}: expected seconds > 0", n + 1)),
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_string(v: &str) -> Option<String> {
    let v = v.trim();
    v.strip_prefix('"')?.strip_suffix('"').map(str::to_string)
}

fn parse_string_list(v: &str) -> Option<Vec<String>> {
    let inner = v.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut out = Vec::new();
    for item in inner.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        out.push(parse_string(item)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn default_bindings() {
        let c = Config::default();
        assert_eq!(
            c.action_for(&ev(KeyCode::F(1), KeyModifiers::NONE)),
            Some(Action::Next)
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::F(13), KeyModifiers::NONE)),
            Some(Action::Next)
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::Left, KeyModifiers::NONE)),
            Some(Action::Prev)
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::Right, KeyModifiers::NONE)),
            Some(Action::Next)
        );
        assert_eq!(c.action_for(&ev(KeyCode::F(2), KeyModifiers::NONE)), None);
        assert_eq!(
            c.action_for(&ev(KeyCode::Enter, KeyModifiers::NONE)),
            Some(Action::Refresh)
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::Char('c'), KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            c.action_for(&ev(KeyCode::Char('x'), KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn parse_file() {
        let text = r#"
# comment
[refresh]
usage = 2
other = 7.5   # trailing comment
[keys]
prev = ["F1", "Left"]
next = ["F2"]
quit = ["Ctrl-c", "q"]
[startup]
splash = 0
[paths]
bl_power = "/tmp/bl"
console = ""
"#;
        let (c, w) = Config::parse(text);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.refresh_usage, Duration::from_secs(2));
        assert_eq!(c.refresh_other, Duration::from_secs_f64(7.5));
        assert_eq!(c.sleep_poll, Duration::from_secs(10));
        assert_eq!(c.splash, Duration::ZERO);
        assert_eq!(c.bl_power_path, "/tmp/bl");
        assert_eq!(c.console_path, "");
        assert_eq!(c.keys.len(), 5);
        assert_eq!(c.action_for(&ev(KeyCode::F(13), KeyModifiers::NONE)), None);
        assert_eq!(
            c.action_for(&ev(KeyCode::Char('q'), KeyModifiers::NONE)),
            Some(Action::Quit)
        );
    }

    #[test]
    fn parse_warnings() {
        let (c, w) = Config::parse(
            "[refresh]\nusage = -1\n[keys]\nfoo = [\"F1\"]\nnext = [\"Bogus\"]\nnonsense\n",
        );
        assert_eq!(c.refresh_usage, Duration::from_secs(1));
        assert_eq!(w.len(), 4, "{w:?}");
    }

    #[test]
    fn key_names() {
        assert_eq!(
            Key::parse("F20"),
            Some(Key {
                code: KeyCode::F(20),
                ctrl: false
            })
        );
        assert_eq!(
            Key::parse("Ctrl-x"),
            Some(Key {
                code: KeyCode::Char('x'),
                ctrl: true
            })
        );
        assert_eq!(
            Key::parse("Space"),
            Some(Key {
                code: KeyCode::Char(' '),
                ctrl: false
            })
        );
        assert_eq!(Key::parse("xyz"), None);
        assert_eq!(Key::parse(""), None);
    }
}
