//! Screen 4: what the box is (host, model, OS, kernel, date, uptime) and what
//! can be switched: screen, network, ssh, http, power.
//!
//! Joystick up/down moves between the actions and its press opens a
//! confirmation that starts on "no": the joystick flips the answer and a
//! second press carries it out. KEY3, or leaving the dialog alone for
//! `CONFIRM_TIMEOUT`, closes it as "no".
//!
//! None of it needs root once `install.sh --system` has put the polkit rule
//! (power off, network control, the listed units) and the udev rule
//! (backlight) in place. Nothing is switched off for good: services are
//! stopped, never disabled, and network devices disconnected, not
//! NetworkManager's saved `networking off`. A reboot brings everything back.

use super::Screen;
use crate::config::Action;
use crate::{fmt, sys, theme, ui};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// A dialog left alone this long closes as "no".
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(15);

/// `bl_power` value that switches the backlight off, as the idle blanker does.
const BL_OFF: u8 = 4;

/// The ssh unit on Debian. `ssh.socket` is handled alongside when it exists,
/// since a listening socket would start the service again on the next login.
const SSH_UNIT: &str = "ssh";
/// HTTP servers looked for, in this order; the first one installed is used.
/// `deploy/lcdtop.rules` allows exactly these units: keep the two in step.
const HTTP_UNITS: [&str; 5] = ["nginx", "apache2", "lighttpd", "caddy", "httpd"];

/// NetworkManager device types the network row switches. Loopback, p2p and
/// the like are left alone.
const NET_KINDS: [&str; 2] = ["ethernet", "wifi"];

/// `nmcli device connect` takes one device at a time.
const NET_CONNECT: &str = r#"for d; do nmcli -w 30 device connect "$d" >/dev/null || exit 1; done"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Svc {
    Ssh,
    Http,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    ScreenOff,
    Network,
    Service(Svc),
    PowerOff,
}

const ITEMS: [Item; 5] = [
    Item::ScreenOff,
    Item::Network,
    Item::Service(Svc::Ssh),
    Item::Service(Svc::Http),
    Item::PowerOff,
];

/// A service as last probed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Service {
    /// Unit name without suffix (`ssh`, `nginx`); None = not installed.
    unit: Option<String>,
    /// A `<unit>.socket` exists and is stopped together with the service.
    socket: bool,
    active: bool,
}

struct Confirm {
    item: Item,
    /// For a service: start it (true) or stop it (false), fixed when the
    /// dialog opens so the answer cannot change under the question.
    start: bool,
    yes: bool,
    since: Instant,
}

/// A command started by an action, reaped on a later refresh.
struct Job {
    item: Item,
    start: bool,
    child: Child,
}

/// What a probe found: one `nmcli` for the network devices, one
/// `systemctl show` for the services, and what each action is missing.
struct Probe {
    net: Vec<sys::NmDevice>,
    ssh: Service,
    http: Service,
    blocked: [Option<&'static str>; ITEMS.len()],
}

impl Probe {
    /// Runs the commands: call it off the UI thread.
    fn run(bl_power_path: &str) -> Probe {
        let nmcli = sys::can_run("nmcli");
        let systemd = sys::can_run("systemctl");
        let net: Vec<sys::NmDevice> = if nmcli {
            sys::nm_devices()
                .unwrap_or_default()
                .into_iter()
                .filter(|d| NET_KINDS.contains(&d.kind.as_str()))
                .collect()
        } else {
            Vec::new()
        };
        let mut ids = vec![format!("{SSH_UNIT}.service"), format!("{SSH_UNIT}.socket")];
        ids.extend(HTTP_UNITS.iter().map(|u| format!("{u}.service")));
        let st = if systemd { sys::unit_states(&ids) } else { Vec::new() };
        let at = |i: usize| st.get(i).cloned().unwrap_or_default();
        let (svc, sock) = (at(0), at(1));
        let ssh = Service {
            unit: svc.loaded.then(|| SSH_UNIT.to_string()),
            socket: sock.loaded,
            active: svc.active || sock.active,
        };
        let http = HTTP_UNITS
            .iter()
            .enumerate()
            .map(|(i, u)| (u, at(2 + i)))
            .find(|(_, s)| s.loaded)
            .map(|(u, s)| Service {
                unit: Some(u.to_string()),
                socket: false,
                active: s.active,
            })
            .unwrap_or_default();
        let svc = |s: &Service| match (systemd, &s.unit) {
            (false, _) => Some("no systemd"),
            (true, None) => Some("none"),
            (true, Some(_)) => None,
        };
        let blocked = [
            sys::backlight_access(bl_power_path).err(),
            if !nmcli {
                Some("no nmcli")
            } else if net.is_empty() {
                Some("none")
            } else {
                None
            },
            svc(&ssh),
            svc(&http),
            if systemd { None } else { Some("no systemd") },
        ];
        Probe { net, ssh, http, blocked }
    }
}

pub struct System {
    bl_power_path: String,
    // What the box is. Static ones are read once.
    host: Option<String>,
    model: Option<String>,
    os: Option<String>,
    kernel: Option<String>,
    uptime: Option<f64>,

    /// Ethernet and wifi devices, as NetworkManager last reported them.
    net: Vec<sys::NmDevice>,
    ssh: Service,
    http: Service,
    /// The states above come from a probe since the screen was entered.
    /// Until then the rows show no state and the press does nothing, so a
    /// dialog never asks a question built on an old answer.
    probed: bool,
    /// The probe running in the background: nmcli and systemctl take half a
    /// second on a Pi 2, which the panel must not wait for.
    probing: Option<Receiver<Probe>>,
    cursor: usize,
    confirm: Option<Confirm>,
    job: Option<Job>,
    /// Why each action cannot run right now; `None` = available.
    blocked: [Option<&'static str>; ITEMS.len()],
    /// Outcome of the last action, shown under the list.
    status: Option<(String, Style)>,
    now: Option<Instant>,
}

impl System {
    pub fn new(bl_power_path: String) -> System {
        System {
            bl_power_path,
            host: None,
            model: None,
            os: None,
            kernel: None,
            uptime: None,
            net: Vec::new(),
            ssh: Service::default(),
            http: Service::default(),
            probed: false,
            probing: None,
            cursor: 0,
            confirm: None,
            job: None,
            blocked: [None; ITEMS.len()],
            status: None,
            now: None,
        }
    }

    fn service(&self, svc: Svc) -> &Service {
        match svc {
            Svc::Ssh => &self.ssh,
            Svc::Http => &self.http,
        }
    }

    fn net_on(&self) -> bool {
        self.net.iter().any(|d| d.connected())
    }

    fn net_names(&self, f: impl Fn(&sys::NmDevice) -> bool) -> Vec<String> {
        self.net
            .iter()
            .filter(|d| f(d))
            .map(|d| d.name.clone())
            .collect()
    }

    /// Whether the row's thing is on now, which decides what its dialog asks.
    fn is_on(&self, item: Item) -> bool {
        match item {
            Item::Network => self.net_on(),
            Item::Service(svc) => self.service(svc).active,
            Item::ScreenOff | Item::PowerOff => true,
        }
    }

    /// Start a probe in the background unless one is already running.
    fn probe(&mut self) {
        if self.probing.is_none() {
            self.reprobe();
        }
    }

    /// Start a fresh probe, dropping the answer of any older one: it may
    /// predate a switch that has just been made.
    fn reprobe(&mut self) {
        let (tx, rx) = mpsc::channel();
        let path = self.bl_power_path.clone();
        std::thread::spawn(move || {
            // The receiver is gone when a newer probe replaced this one.
            let _ = tx.send(Probe::run(&path));
        });
        self.probing = Some(rx);
    }

    /// Take the probe's answer if it is in; true when the screen changed.
    fn collect_probe(&mut self) -> bool {
        let Some(rx) = &self.probing else { return false };
        match rx.try_recv() {
            Ok(p) => {
                self.apply(p);
                self.probing = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.probing = None;
                false
            }
        }
    }

    fn apply(&mut self, p: Probe) {
        self.net = p.net;
        self.ssh = p.ssh;
        self.http = p.http;
        self.blocked = p.blocked;
        self.probed = true;
    }

    fn set_status(&mut self, msg: impl Into<String>, style: Style) {
        self.status = Some((msg.into(), style));
    }

    /// The row's name; its state, on or off, goes on the right.
    fn label(&self, item: Item) -> String {
        match item {
            Item::ScreenOff => "screen".into(),
            Item::Network => "network".into(),
            Item::Service(Svc::Ssh) => "ssh".into(),
            Item::Service(Svc::Http) => "http".into(),
            Item::PowerOff => "power".into(),
        }
    }

    /// What an action is called in status and error lines.
    fn action_name(&self, item: Item) -> String {
        match item {
            Item::ScreenOff => "screen off".into(),
            Item::PowerOff => "power off".into(),
            _ => self.label(item),
        }
    }

    fn unit_name(&self, svc: Svc) -> String {
        self.service(svc).unit.clone().unwrap_or_else(|| "?".into())
    }

    fn question(&self, c: &Confirm) -> String {
        match c.item {
            Item::ScreenOff => "screen off?".into(),
            Item::Network => format!("network {}?", if c.start { "on" } else { "off" }),
            Item::Service(_) => format!(
                "{} {}?",
                if c.start { "start" } else { "stop" },
                self.label(c.item)
            ),
            Item::PowerOff => "power off?".into(),
        }
    }

    fn explain(&self, item: Item, start: bool) -> String {
        match item {
            Item::ScreenOff => {
                "Backlight off now. Any button wakes it, as after the idle timeout.".into()
            }
            Item::Network if start => {
                let devs = self.net_names(|d| !d.connected()).join(", ");
                format!("Reconnects {devs}.")
            }
            Item::Network => {
                let devs = self.net_names(|d| d.connected()).join(", ");
                format!("Disconnects {devs}. ssh drops: switch it back on here, or reboot.")
            }
            Item::Service(svc) if start => format!("Starts {} again.", self.unit_name(svc)),
            Item::Service(Svc::Ssh) => {
                "Stops sshd until started here or a reboot. Open sessions stay.".into()
            }
            Item::Service(svc) => {
                format!(
                    "Stops {} until started here or a reboot.",
                    self.unit_name(svc)
                )
            }
            Item::PowerOff => "Shuts the Pi down. Unplug once the green LED stops blinking.".into(),
        }
    }

    /// Whether the dialog wears the red band: the action takes something away
    /// that the panel alone may not get back quickly.
    fn risky(item: Item, start: bool) -> bool {
        match item {
            Item::ScreenOff => false,
            Item::Service(_) | Item::Network => !start,
            _ => true,
        }
    }

    /// The joystick press on an entry: open its dialog, or say why not.
    fn select(&mut self, now: Instant) {
        let item = ITEMS[self.cursor];
        if !self.probed {
            // The states are not in yet; they will be in a moment.
            return;
        }
        if let Some(job) = &self.job {
            let busy = format!("busy: {}", self.action_name(job.item));
            self.set_status(busy, theme::WARN);
            return;
        }
        match self.blocked[self.cursor] {
            Some("no perm") => {
                self.set_status("bl_power is root-only: run make install-system", theme::BAD)
            }
            Some(why) => self.set_status(format!("unavailable: {why}"), theme::BAD),
            None => {
                let start = !self.is_on(item);
                self.confirm = Some(Confirm {
                    item,
                    start,
                    yes: false,
                    since: now,
                });
            }
        }
    }

    fn run(&mut self, item: Item, start: bool) {
        match item {
            Item::ScreenOff => {
                // The main loop sees bl_power at 4 on its next pass and goes
                // to sleep exactly as after the idle blanker; its wake path
                // writes 0 back.
                match sys::set_backlight_power(&self.bl_power_path, BL_OFF) {
                    Ok(()) => self.status = None,
                    Err(e) => self.set_status(format!("screen off failed: {e}"), theme::BAD),
                }
            }
            _ => match self.command(item, start) {
                Some(mut cmd) => self.spawn(item, start, &mut cmd),
                None => self.set_status("network: no device to switch (cable?)", theme::BAD),
            },
        }
    }

    /// The command behind a network, service or power action; None when the
    /// network has no device to switch. Every one of them lasts until the
    /// next boot at most: devices are disconnected (NetworkManager keeps
    /// that in /run), units stopped or started (never disabled or masked),
    /// and the polkit rule grants nothing more. The test
    /// `nothing_outlives_a_reboot` holds the list to that.
    fn command(&self, item: Item, start: bool) -> Option<Command> {
        let mut cmd;
        match item {
            Item::Network => {
                // Only "disconnected" devices can be connected: "unavailable"
                // means no cable or no carrier, which no command fixes. Not
                // `nmcli networking off`: NetworkManager saves that one in
                // /var/lib and it would survive the reboot.
                let devs = if start {
                    self.net_names(|d| d.state == "disconnected")
                } else {
                    self.net_names(|d| d.connected())
                };
                if devs.is_empty() {
                    return None;
                }
                if start {
                    cmd = Command::new("sh");
                    cmd.arg("-c").arg(NET_CONNECT).arg("sh").args(&devs);
                } else {
                    cmd = Command::new("nmcli");
                    cmd.args(["device", "disconnect"]).args(&devs);
                }
            }
            Item::Service(svc) => {
                let s = self.service(svc);
                let unit = s.unit.clone().unwrap_or_default();
                cmd = Command::new("systemctl");
                // Fail at once instead of spawning a password agent that has
                // no terminal to ask on.
                cmd.arg("--no-ask-password");
                if start {
                    cmd.arg("start").arg(format!("{unit}.service"));
                } else {
                    cmd.arg("stop");
                    if s.socket {
                        cmd.arg(format!("{unit}.socket"));
                    }
                    cmd.arg(format!("{unit}.service"));
                }
            }
            Item::PowerOff => {
                cmd = Command::new("systemctl");
                cmd.args(["--no-ask-password", "poweroff"]);
            }
            Item::ScreenOff => return None,
        }
        Some(cmd)
    }

    fn spawn(&mut self, item: Item, start: bool, cmd: &mut Command) {
        // No stdin: polkit must not find a tty to ask a password on.
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        match child {
            Ok(child) => {
                self.job = Some(Job { item, start, child });
                let msg = match item {
                    Item::Network => (if start {
                        "connecting..."
                    } else {
                        "disconnecting..."
                    })
                    .to_string(),
                    Item::Service(svc) => format!(
                        "{} {}...",
                        if start { "starting" } else { "stopping" },
                        self.label(Item::Service(svc))
                    ),
                    _ => "powering off...".to_string(),
                };
                self.set_status(msg, theme::WARN);
            }
            Err(e) => self.set_status(
                format!("{} failed: {e}", self.action_name(item)),
                theme::BAD,
            ),
        }
    }

    /// Collect a finished job and turn its exit into a status line; true
    /// when there was one.
    fn reap(&mut self) -> bool {
        let Some(job) = self.job.as_mut() else { return false };
        if let Ok(None) = job.child.try_wait() {
            return false;
        }
        let job = self.job.take().expect("checked above");
        let (item, start) = (job.item, job.start);
        match job.child.wait_with_output() {
            Ok(out) if out.status.success() => match item {
                Item::Network => {
                    self.set_status(if start { "network on" } else { "network off" }, theme::OK)
                }
                Item::Service(svc) => {
                    let done = if start { "started" } else { "stopped" };
                    let msg = format!("{} {done}", self.label(Item::Service(svc)));
                    self.set_status(msg, theme::OK)
                }
                // logind accepted it; SIGTERM arrives shortly.
                _ => self.set_status("powering off, bye", theme::WARN),
            },
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                let msg = explain_failure(&self.action_name(item), &err, out.status.code());
                self.set_status(msg, theme::BAD);
            }
            Err(e) => self.set_status(
                format!("{} failed: {e}", self.action_name(item)),
                theme::BAD,
            ),
        }
        if matches!(item, Item::Service(_) | Item::Network) {
            self.reprobe();
        }
        true
    }

    /// The block that used to open the Info screen.
    fn render_about(&self, w: usize, l: &mut Vec<Line<'static>>) {
        let label_w = 7.min(w);
        let or_na = |v: &Option<String>| v.clone().unwrap_or_else(|| "n/a".into());
        l.push(ui::section(
            "system",
            concat!("v", env!("CARGO_PKG_VERSION")),
            w,
        ));
        l.push(ui::kv(
            "host",
            label_w,
            &or_na(&self.host),
            theme::STRONG,
            w,
        ));
        l.push(ui::kv(
            "model",
            label_w,
            &or_na(&self.model),
            theme::VALUE,
            w,
        ));
        l.push(ui::kv("os", label_w, &or_na(&self.os), theme::VALUE, w));
        l.push(ui::kv(
            "kernel",
            label_w,
            &or_na(&self.kernel),
            theme::VALUE,
            w,
        ));
        let date = fmt::now_local();
        l.push(ui::kv(
            "date",
            label_w,
            &date[..date.len().min(10)],
            theme::VALUE,
            w,
        ));
        let up = match self.uptime {
            Some(s) => fmt::uptime(s as u64),
            None => "n/a".into(),
        };
        l.push(ui::kv("up", label_w, &up, theme::VALUE, w));
    }

    fn render_list(&self, w: usize, l: &mut Vec<Line<'static>>) {
        l.push(ui::section("actions", "", w));
        for (i, item) in ITEMS.iter().enumerate() {
            let selected = i == self.cursor;
            let (right, right_style) = match (self.blocked[i], item) {
                // Not probed yet: no state rather than a guess.
                _ if !self.probed => (String::new(), theme::VALUE),
                (Some(why), _) => (why.to_string(), theme::MUTED),
                // The screen and the Pi are always on here: shown at all,
                // running at all.
                (None, item) if self.is_on(*item) => ("on".to_string(), theme::OK),
                (None, _) => ("off".to_string(), theme::WARN),
            };
            let left = format!(" {}", self.label(*item));
            let right = if right.is_empty() {
                right
            } else {
                format!("{right} ")
            };
            let gap = w.saturating_sub(left.len() + right.len());
            let (style, right_style) = if selected {
                (theme::SELECTED, theme::SELECTED)
            } else if self.blocked[i].is_none() || !self.probed {
                (theme::VALUE, right_style)
            } else {
                (theme::MUTED, theme::MUTED)
            };
            let fill = if selected {
                theme::SELECTED
            } else {
                Style::default()
            };
            l.push(ui::fit(
                vec![
                    Span::styled(left, style),
                    Span::styled(" ".repeat(gap), fill),
                    Span::styled(right, right_style),
                ],
                w,
                fill,
            ));
        }
        // The last outcome first: it matters more than the description and
        // the panel may cut whatever comes last.
        if let Some((msg, style)) = &self.status {
            for s in fmt::wrap(msg, w.saturating_sub(1)) {
                l.push(ui::text(&format!(" {s}"), *style, w));
            }
        }
        let item = ITEMS[self.cursor];
        let start = !self.is_on(item);
        for s in fmt::wrap(&self.explain(item, start), w.saturating_sub(1)) {
            l.push(ui::text(&format!(" {s}"), theme::MUTED, w));
        }
    }

    fn render_confirm(&self, c: &Confirm, w: usize, l: &mut Vec<Line<'static>>) {
        let risky = Self::risky(c.item, c.start);
        let left = self
            .now
            .map(|now| {
                CONFIRM_TIMEOUT
                    .saturating_sub(now.duration_since(c.since))
                    .as_secs()
            })
            .map(|s| format!("{s}s"))
            .unwrap_or_default();
        let band = ui::section(&self.question(c), &left, w);
        if risky {
            // Same band, red: restyle every span so it reads as a warning.
            let spans = band
                .spans
                .into_iter()
                .map(|s| Span::styled(s.content, theme::DANGER))
                .collect();
            l.push(ui::fit(spans, w, theme::DANGER));
        } else {
            l.push(band);
        }
        l.push(ui::blank(w));
        for s in fmt::wrap(&self.explain(c.item, c.start), w.saturating_sub(1)) {
            l.push(ui::text(&format!(" {s}"), theme::VALUE, w));
        }
        l.push(ui::blank(w));
        let (no, yes) = ("  no  ", "  yes  ");
        let yes_on = if risky {
            theme::DANGER
        } else {
            theme::SELECTED
        };
        let gap = 3usize;
        let pad = w.saturating_sub(no.len() + gap + yes.len()) / 2;
        l.push(ui::fit(
            vec![
                Span::styled(" ".repeat(pad), Style::default()),
                Span::styled(
                    no,
                    if c.yes {
                        theme::MENU_OFF
                    } else {
                        theme::SELECTED
                    },
                ),
                Span::styled(" ".repeat(gap), Style::default()),
                Span::styled(yes, if c.yes { yes_on } else { theme::MENU_OFF }),
            ],
            w,
            Style::default(),
        ));
        l.push(ui::blank(w));
        l.push(ui::text(" joystick: no / yes", theme::MUTED, w));
        l.push(ui::text(" press: ok    k3: cancel", theme::MUTED, w));
    }
}

/// A one-line reason for a failed command, pointing at the fix when it is
/// the missing polkit rule.
/// A status line from a failed command's stderr. systemctl puts the reason
/// first and ends with "See system logs and 'systemctl status ...'", so the
/// whole text is searched and the first line that is not that hint is shown.
fn explain_failure(label: &str, stderr: &str, code: Option<i32>) -> String {
    let low = stderr.to_ascii_lowercase();
    if low.contains("authentication")
        || low.contains("not authorized")
        || low.contains("access denied")
    {
        return format!("{label}: not allowed, run make install-system");
    }
    let reason = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("See system logs"))
        .unwrap_or("");
    match (reason, code) {
        ("", Some(c)) => format!("{label} failed (exit {c})"),
        ("", None) => format!("{label} failed"),
        (msg, _) => format!("{label} failed: {msg}"),
    }
}

impl Screen for System {
    fn name(&self) -> &'static str {
        "sys"
    }

    /// Only the dialog uses KEY3. `lcdctl` tells this screen apart by the
    /// menu ending in `sys` (no hint) or in `cancel`.
    fn toggle_hint(&self) -> Option<&'static str> {
        self.confirm.as_ref().map(|_| "cancel")
    }

    /// Draws at once with the rows' states left blank; they fill in when
    /// the background probe answers.
    fn enter(&mut self) {
        self.probed = false;
        self.reprobe();
    }

    fn refresh(&mut self, now: Instant) {
        self.now = Some(now);
        if self.host.is_none() {
            // Static for the life of the process; read once.
            self.host = sys::hostname();
            self.model = sys::model();
            self.os = sys::os_name();
            self.kernel = sys::kernel();
        }
        self.uptime = sys::uptime_secs();
        match &self.confirm {
            Some(c) if now.duration_since(c.since) >= CONFIRM_TIMEOUT => {
                self.confirm = None;
                self.set_status("cancelled: no answer", theme::MUTED);
            }
            Some(_) => {}
            // Not while a dialog is open: it refreshes every second, and its
            // question was fixed when it opened anyway.
            None => self.probe(),
        }
    }

    fn capture(&mut self, action: Action, now: Instant) -> bool {
        if action == Action::Quit {
            return false;
        }
        if let Some(c) = &mut self.confirm {
            match action {
                Action::Up | Action::Down | Action::Prev | Action::Next => c.yes = !c.yes,
                Action::Refresh => {
                    let c = self.confirm.take().expect("checked above");
                    if c.yes {
                        self.run(c.item, c.start);
                    } else {
                        self.set_status("cancelled", theme::MUTED);
                    }
                }
                Action::Toggle => {
                    self.confirm = None;
                    self.set_status("cancelled", theme::MUTED);
                }
                Action::Wake => {}
                Action::Quit => unreachable!(),
            }
            return true;
        }
        match action {
            Action::Up => self.cursor = self.cursor.saturating_sub(1),
            Action::Down => self.cursor = (self.cursor + 1).min(ITEMS.len() - 1),
            Action::Refresh => self.select(now),
            _ => return false,
        }
        true
    }

    fn render(&mut self, width: usize, height: usize) -> Vec<Line<'static>> {
        let mut l = Vec::with_capacity(height);
        if let Some(c) = &self.confirm {
            self.render_confirm(c, width, &mut l);
        } else {
            self.render_about(width, &mut l);
            self.render_list(width, &mut l);
        }
        l.truncate(height);
        l
    }

    fn poll(&mut self) -> bool {
        // Both, not either: each one may have news.
        let reaped = self.reap();
        self.collect_probe() | reaped
    }

    fn waiting(&self) -> bool {
        self.probing.is_some() || self.job.is_some()
    }

    /// The dialog's countdown ticks every second.
    fn fast(&self) -> bool {
        self.confirm.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &mut System) -> Vec<String> {
        s.render(32, 19).iter().map(ui::to_text).collect()
    }

    /// Every action available, ssh running and nginx stopped.
    fn sys_all_available() -> System {
        let mut s = System::new("/nonexistent".into());
        s.ssh = Service {
            unit: Some("ssh".into()),
            socket: false,
            active: true,
        };
        s.http = Service {
            unit: Some("nginx".into()),
            socket: false,
            active: false,
        };
        s.net = vec![sys::NmDevice {
            name: "eth0".into(),
            kind: "ethernet".into(),
            state: "connected".into(),
        }];
        s.blocked = [None; ITEMS.len()];
        s.probed = true;
        s
    }

    fn to(s: &mut System, item: Item) {
        s.cursor = ITEMS.iter().position(|i| *i == item).unwrap();
    }

    #[test]
    fn dialog_defaults_to_no_and_no_cancels() {
        let mut s = sys_all_available();
        let t = Instant::now();
        for _ in 0..ITEMS.len() + 1 {
            assert!(s.capture(Action::Down, t));
        }
        assert_eq!(ITEMS[s.cursor], Item::PowerOff, "clamped at the last entry");
        assert!(s.capture(Action::Refresh, t));
        let c = s.confirm.as_ref().expect("dialog open");
        assert_eq!(c.item, Item::PowerOff);
        assert!(!c.yes);
        assert!(text(&mut s)[0].starts_with(" power off?"));
        // Press on "no": nothing runs.
        assert!(s.capture(Action::Refresh, t));
        assert!(s.confirm.is_none() && s.job.is_none());
        assert_eq!(s.status.as_ref().unwrap().0, "cancelled");
    }

    #[test]
    fn joystick_flips_and_k3_cancels() {
        let mut s = sys_all_available();
        let t = Instant::now();
        s.capture(Action::Refresh, t);
        s.capture(Action::Next, t);
        assert!(s.confirm.as_ref().unwrap().yes);
        s.capture(Action::Up, t);
        assert!(!s.confirm.as_ref().unwrap().yes);
        assert_eq!(s.toggle_hint(), Some("cancel"));
        assert!(s.capture(Action::Toggle, t));
        assert!(s.confirm.is_none());
        assert_eq!(s.toggle_hint(), None);
    }

    #[test]
    fn service_dialog_asks_the_opposite_of_its_state() {
        let mut s = sys_all_available();
        let t = Instant::now();
        to(&mut s, Item::Service(Svc::Ssh));
        s.capture(Action::Refresh, t);
        assert!(text(&mut s)[0].starts_with(" stop ssh?"));
        s.capture(Action::Toggle, t);
        to(&mut s, Item::Service(Svc::Http));
        s.capture(Action::Refresh, t);
        assert!(text(&mut s)[0].starts_with(" start http?"));
        s.capture(Action::Toggle, t);
        to(&mut s, Item::Network);
        s.capture(Action::Refresh, t);
        let t0 = text(&mut s);
        assert!(t0[0].starts_with(" network off?"), "{t0:#?}");
        assert!(
            t0.iter().any(|l| l.contains("Disconnects eth0.")),
            "{t0:#?}"
        );
        s.capture(Action::Toggle, t);
        s.net[0].state = "disconnected".into();
        s.capture(Action::Refresh, t);
        assert!(text(&mut s)[0].starts_with(" network on?"));
    }

    #[test]
    fn list_shows_about_block_and_service_states() {
        let mut s = sys_all_available();
        let t = text(&mut s);
        assert!(t[0].starts_with(" system"));
        assert!(t.iter().any(|l| l.starts_with("kernel")));
        assert!(
            t.iter()
                .any(|l| l.starts_with(" ssh") && l.trim_end().ends_with("on")),
            "{t:#?}"
        );
        assert!(
            t.iter()
                .any(|l| l.starts_with(" http ") && l.trim_end().ends_with("off")),
            "{t:#?}"
        );
        for row in [" screen ", " network ", " power "] {
            assert!(
                t.iter()
                    .any(|l| l.starts_with(row) && l.trim_end().ends_with("on")),
                "{row}: {t:#?}"
            );
        }
    }

    /// Entering draws at once: the rows are there with no state, a press
    /// does nothing, and the states fill in when the probe answers.
    #[test]
    fn enter_draws_before_the_probe_answers() {
        let mut s = sys_all_available();
        s.enter();
        let t = text(&mut s);
        for row in [" screen", " network", " ssh", " http", " power"] {
            let line = t.iter().find(|l| l.starts_with(row)).expect(row);
            assert_eq!(line.trim_end(), row, "no state yet: {t:#?}");
        }
        assert!(t.iter().all(|l| !l.to_ascii_lowercase().contains("loading")));
        to(&mut s, Item::PowerOff);
        assert!(s.capture(Action::Refresh, Instant::now()));
        assert!(s.confirm.is_none(), "no dialog on a state not probed yet");

        assert!(s.waiting());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !s.poll() {
            assert!(Instant::now() < deadline, "probe never answered");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(s.probed && !s.waiting());
        // Fake data on a Mac, the runner's own state in CI: either way the
        // power row now says something (on, or why not).
        let t = text(&mut s);
        let power = t.iter().find(|l| l.starts_with(" power")).unwrap();
        assert_ne!(power.trim_end(), " power", "{t:#?}");
    }

    #[test]
    fn dialog_times_out_as_no() {
        let mut s = sys_all_available();
        let t = Instant::now();
        s.capture(Action::Refresh, t);
        s.capture(Action::Down, t);
        s.refresh(t + CONFIRM_TIMEOUT);
        assert!(s.confirm.is_none());
        assert!(s.job.is_none());
    }

    #[test]
    fn blocked_entry_does_not_open_a_dialog() {
        let mut s = sys_all_available();
        s.blocked[1] = Some("no nmcli");
        to(&mut s, Item::Network);
        s.capture(Action::Refresh, Instant::now());
        assert!(s.confirm.is_none());
        assert!(text(&mut s)
            .iter()
            .any(|l| l.contains("unavailable: no nmcli")));
    }

    #[test]
    fn screen_off_writes_the_backlight() {
        let dir = std::env::temp_dir().join(format!("lcdtop-sys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bl = dir.join("bl_power");
        std::fs::write(&bl, "0\n").unwrap();
        let mut s = sys_all_available();
        s.bl_power_path = bl.to_string_lossy().into_owned();
        let t = Instant::now();
        s.capture(Action::Refresh, t);
        s.capture(Action::Down, t);
        s.capture(Action::Refresh, t);
        assert_eq!(sys::backlight_power(&bl.to_string_lossy()), Some(BL_OFF));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unused_keys_pass_through_outside_the_dialog() {
        let mut s = sys_all_available();
        let t = Instant::now();
        assert!(!s.capture(Action::Next, t));
        assert!(!s.capture(Action::Toggle, t));
        assert!(!s.capture(Action::Quit, t));
        assert!(!s.capture(Action::Wake, t));
        // `lcdctl` wakes the app with Wake: it must not touch an open dialog.
        s.capture(Action::Refresh, t);
        s.capture(Action::Wake, t);
        let c = s.confirm.as_ref().expect("still open");
        assert!(!c.yes);
    }

    #[test]
    fn renders_within_bounds() {
        let mut s = sys_all_available();
        s.set_status(
            "a rather long status message that has to wrap over lines",
            theme::BAD,
        );
        for (w, h) in [(32, 19), (10, 5), (1, 1), (0, 0)] {
            let lines: Vec<String> = s.render(w, h).iter().map(ui::to_text).collect();
            assert!(lines.len() <= h);
            assert!(
                lines.iter().all(|l| l.chars().count() == w && l.is_ascii()),
                "{lines:#?}"
            );
            s.capture(Action::Refresh, Instant::now());
        }
    }

    /// Every switch must come back by itself on the next boot: units are
    /// only started or stopped (enable, disable and mask are what a reboot
    /// would keep), devices only disconnected (not `networking off` nor a
    /// connection's saved autoconnect), and the polkit rule grants no more.
    #[test]
    fn nothing_outlives_a_reboot() {
        let mut s = sys_all_available();
        s.ssh.socket = true;
        s.net.push(sys::NmDevice {
            name: "wlan0".into(),
            kind: "wifi".into(),
            state: "disconnected".into(),
        });
        let mut seen = 0;
        for item in ITEMS {
            for start in [false, true] {
                let Some(cmd) = s.command(item, start) else {
                    continue;
                };
                seen += 1;
                let prog = cmd.get_program().to_string_lossy().into_owned();
                let args: Vec<String> = cmd
                    .get_args()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                match prog.as_str() {
                    "systemctl" => {
                        assert!(
                            args[0] == "--no-ask-password"
                                && ["start", "stop", "poweroff"].contains(&args[1].as_str()),
                            "{args:?}"
                        )
                    }
                    "nmcli" => assert_eq!(args[..2], ["device", "disconnect"]),
                    "sh" => assert_eq!(args[1], NET_CONNECT),
                    _ => panic!("unexpected command {prog} {args:?}"),
                }
            }
        }
        assert_eq!(
            seen, 8,
            "network, ssh, http: both ways; power off: either flag"
        );
        assert!(NET_CONNECT.contains("nmcli -w 30 device connect"));
        for persistent in ["networking", "modify", "autoconnect"] {
            assert!(!NET_CONNECT.contains(persistent));
        }

        let rules = include_str!("../../deploy/lcdtop.rules");
        assert!(
            !rules.contains("manage-unit-files"),
            "enable/disable must stay root-only"
        );
        assert!(
            rules.contains(r#"LCDTOP_VERBS = ["start", "stop", "restart"]"#),
            "verbs widened?"
        );
        for u in HTTP_UNITS.iter().chain([&SSH_UNIT]) {
            assert!(
                rules.contains(&format!("\"{u}.service\"")),
                "{u} missing from lcdtop.rules"
            );
        }
    }

    #[test]
    fn failures_point_at_the_fix() {
        let m = explain_failure(
            "power off",
            "Call to PowerOff failed: Interactive authentication required.",
            Some(1),
        );
        assert_eq!(m, "power off: not allowed, run make install-system");
        // What systemctl printed on the Pi without the polkit rule.
        let stderr = "Failed to stop nginx.service: Interactive authentication required.\n\
                      See system logs and 'systemctl status nginx.service' for details.\n";
        assert_eq!(explain_failure("http", stderr, Some(1)), "http: not allowed, run make install-system");
        let stderr = "Failed to stop nginx.service: Unit nginx.service not loaded.\n\
                      See system logs and 'systemctl status nginx.service' for details.\n";
        assert_eq!(
            explain_failure("http", stderr, Some(5)),
            "http failed: Failed to stop nginx.service: Unit nginx.service not loaded."
        );
        assert_eq!(
            explain_failure("network", "", Some(4)),
            "network failed (exit 4)"
        );
    }
}
