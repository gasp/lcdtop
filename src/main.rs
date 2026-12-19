//! lcdtop: system status on the 128x128 LCD hat, inside the `lcd` screen
//! session, driven by the hat buttons (delivered as keyboard events).

mod app;
mod config;
mod fmt;
mod parse;
mod screens;
mod splash;
mod sys;
mod theme;
mod ui;

use app::{App, Outcome};
use config::Config;
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::Terminal;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const BLANKED: u8 = 4;
/// How often the main loop looks for a screen's background work while some
/// is in flight: fast enough to look instant, slow enough to cost nothing.
const BACKGROUND_POLL: Duration = Duration::from_millis(30);
/// Steps the startup bar takes; also how often a key can interrupt it.
const SPLASH_FRAMES: u32 = 12;
const USAGE: &str = "\
lcdtop {version}
System status display for the 1.44\" LCD hat.

USAGE: lcdtop [OPTIONS]

OPTIONS:
  --size WxH        Fixed grid (e.g. 32x21) drawn in the terminal's top-left
  --once            Print one frame as plain text and exit
  --html            With --once: the frame as an HTML <pre>, in the console's colours
  --keys CHARS      With --once: press these keys first (h j k l t r w, as from ssh)
  --screen N        Start on screen N (1=Info, 2=Network, 3=Usage, 4=System)
  --config PATH     Config file (default: ~/.lcdtop.toml)
  --bl-power PATH   Backlight power file to follow for sleep
  --console PATH    Console tty to unblank on a key press (empty to disable)
  --no-splash       Skip the startup frame and show the first frame at once
  -h, --help        This help
  -V, --version     Version
";

struct Args {
    size: Option<(u16, u16)>,
    once: bool,
    html: bool,
    keys: String,
    screen: usize,
    config: Option<String>,
    bl_power: Option<String>,
    console: Option<String>,
    no_splash: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        size: None,
        once: false,
        html: false,
        keys: String::new(),
        screen: 0,
        config: None,
        bl_power: None,
        console: None,
        no_splash: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size expects WxH")?;
                let w: u16 = w.parse().map_err(|_| "bad width")?;
                let h: u16 = h.parse().map_err(|_| "bad height")?;
                if w == 0 || h == 0 {
                    return Err("--size must be at least 1x1".into());
                }
                a.size = Some((w, h));
            }
            "--once" => a.once = true,
            "--html" => a.html = true,
            "--keys" => a.keys = value("--keys")?,
            "--screen" => {
                let n: usize = value("--screen")?
                    .parse()
                    .map_err(|_| "bad screen number")?;
                if !(1..=4).contains(&n) {
                    return Err("--screen must be 1, 2, 3 or 4".into());
                }
                a.screen = n - 1;
            }
            "--config" => a.config = Some(value("--config")?),
            "--bl-power" => a.bl_power = Some(value("--bl-power")?),
            "--console" => a.console = Some(value("--console")?),
            "--no-splash" => a.no_splash = true,
            "-h" | "--help" => {
                print!("{}", USAGE.replace("{version}", env!("CARGO_PKG_VERSION")));
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("lcdtop {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => return Err(format!("unknown option '{other}' (try --help)")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("lcdtop: {e}");
            return ExitCode::from(2);
        }
    };
    let (mut cfg, warnings) = match args.config.clone().or_else(Config::default_path) {
        Some(p) => Config::load(&p),
        None => (Config::default(), Vec::new()),
    };
    for w in &warnings {
        eprintln!("lcdtop: config: {w}");
    }
    if let Some(p) = &args.bl_power {
        cfg.bl_power_path = p.clone();
    }
    if let Some(p) = &args.console {
        cfg.console_path = p.clone();
    }
    if args.no_splash {
        cfg.splash = Duration::ZERO;
    }

    if args.once {
        return once(args, cfg);
    }
    match run(args, cfg) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lcdtop: {e}");
            ExitCode::FAILURE
        }
    }
}

/// One frame as plain text or HTML: sample twice so rates and CPU
/// percentages are real. `--keys` presses keys first, to reach a scrolled
/// list or an open dialog. They act for real: a confirmed sys action runs.
fn once(args: Args, cfg: Config) -> ExitCode {
    let (w, h) = args.size.unwrap_or((32, 21));
    let mut app = App::new(cfg, args.screen);
    app.refresh(Instant::now());
    std::thread::sleep(Duration::from_millis(300));
    app.refresh(Instant::now());
    // A dump shows the data, not the blank first frame: wait for the
    // background work (bounded), before the keys too, which act on it.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.waiting() && Instant::now() < deadline {
        app.poll();
        std::thread::sleep(BACKGROUND_POLL);
    }
    for c in args.keys.chars() {
        let key = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char(c),
            crossterm::event::KeyModifiers::NONE,
        );
        if app.on_key(&key, Instant::now()) == Outcome::Quit {
            return ExitCode::SUCCESS;
        }
    }
    let lines = app.render(w as usize, h as usize);
    let mut out = io::stdout().lock();
    if args.html {
        let _ = writeln!(out, "{}", ui::to_html(&lines));
    } else {
        for line in &lines {
            let _ = writeln!(out, "{}", ui::to_text(line));
        }
    }
    ExitCode::SUCCESS
}

/// Terminal state saved before raw mode, restored by the signal handler.
static ORIG_TERMIOS: OnceLock<libc::termios> = OnceLock::new();

/// Restore the terminal from a signal handler: only async-signal-safe calls.
/// Exits with 128 + signal, so the restart wrapper can tell a SIGTERM (restart
/// me, e.g. after an update) from a clean `q` (exit 0).
fn restore_from_signal(sig: libc::c_int) {
    // SAFETY: tcsetattr, write and _exit are async-signal-safe; the termios
    // value was captured before raw mode was enabled.
    unsafe {
        if let Some(t) = ORIG_TERMIOS.get() {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, t);
        }
        let seq = b"\x1b[0m\x1b[?25h\x1b[?1049l\r\n";
        libc::write(
            libc::STDOUT_FILENO,
            seq.as_ptr() as *const libc::c_void,
            seq.len(),
        );
        libc::_exit(128 + sig);
    }
}

fn install_signal_handlers() {
    // SAFETY: termios is plain data; tcgetattr fills it on success.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(libc::STDIN_FILENO, &mut t) == 0 {
            let _ = ORIG_TERMIOS.set(t);
        }
    }
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
        // SAFETY: the handler only performs async-signal-safe operations.
        let _ = unsafe { signal_hook::low_level::register(sig, move || restore_from_signal(sig)) };
    }
}

/// After a wake key the kernel re-initialises the panel asynchronously and
/// `bl_power` stays at 4 for a short while. Wait for it (bounded) so the app
/// settles into the awake state and the next press is a real action instead
/// of being swallowed as another wake key.
fn wait_unblank(blanked: &dyn Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_millis(1500);
    while blanked() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    true
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
        // Clear first: without `altscreen on` in screen, leaving the alternate
        // screen is a no-op and the shell prompt would land on the last row.
        let _ = crossterm::execute!(
            io::stdout(),
            crossterm::terminal::Clear(crossterm::terminal::ClearType::All),
            crossterm::cursor::MoveTo(0, 0),
            crossterm::cursor::Show,
            crossterm::terminal::LeaveAlternateScreen
        );
    }
}

/// The panel-sized sub-rectangle of the terminal.
fn panel_area(full: Rect, size: Option<(u16, u16)>) -> Rect {
    match size {
        Some((w, h)) => Rect::new(0, 0, w, h).intersection(full),
        None => full,
    }
}

type Term = Terminal<CrosstermBackend<io::Stdout>>;

fn run(args: Args, cfg: Config) -> io::Result<()> {
    install_signal_handlers();
    crossterm::terminal::enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut stdout = io::stdout();
    // Clear via crossterm rather than `Terminal::clear`: the latter queries the
    // cursor position (ESC [ 6 n) and a freshly created `screen` window does
    // not answer in time, which made the first start after boot fail.
    crossterm::execute!(
        stdout,
        crossterm::terminal::EnterAlternateScreen,
        crossterm::cursor::Hide,
        crossterm::terminal::Clear(crossterm::terminal::ClearType::All)
    )?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;

    let size = args.size;
    let paint = move |terminal: &mut Term,
                      build: &mut dyn FnMut(usize, usize) -> Vec<Line<'static>>|
          -> io::Result<()> {
        terminal.draw(|frame| {
            let full = frame.area();
            let area = panel_area(full, size);
            let lines = build(area.width as usize, area.height as usize);
            let buf = frame.buffer_mut();
            for (y, line) in lines.iter().enumerate() {
                if (y as u16) < area.height {
                    buf.set_line(area.x, area.y + y as u16, line, area.width);
                }
            }
            if let Some((w, h)) = size {
                // Mark the panel edge when previewing in a bigger terminal.
                if w < full.width {
                    for y in 0..h.min(full.height) {
                        buf.set_string(w, y, "|", Style::default());
                    }
                }
                if h < full.height {
                    let edge = "-".repeat(w.min(full.width) as usize);
                    buf.set_string(0, h, &edge, Style::default());
                    if w < full.width {
                        buf.set_string(w, h, "+", Style::default());
                    }
                }
            }
        })?;
        Ok(())
    };

    let mut app = App::new(cfg, args.screen);
    let bl_path = app.cfg.bl_power_path.clone();
    let console_path = app.cfg.console_path.clone();
    let splash_for = app.cfg.splash;
    let blanked = || sys::backlight_power(&bl_path) == Some(BLANKED);
    // A key while blanked only wakes the panel. Hat buttons already unblanked
    // the console themselves; keys from ssh need the poke to do the same. The
    // sys screen's "screen off" writes bl_power directly, without the console
    // knowing, so no poke undoes it: switch the backlight back on as well.
    // Harmless after an idle blank, which the poke has just undone anyway.
    let wake_panel = || {
        sys::poke_console(&console_path);
        let _ = sys::set_backlight_power(&bl_path, 0);
    };

    let draw = |app: &mut App, terminal: &mut Term| -> io::Result<()> {
        paint(terminal, &mut |w, h| app.render(w, h))
    };

    // Start awake, whatever state the backlight was left in: after a reboot
    // the screen is on even if the backlight driver kept the GPIO low, and a
    // restart of the app (crash, update) never leaves a dark panel behind.
    // Only a backlight lcdtop may not write can still read as blanked here.
    wake_panel();
    if blanked() && !wait_unblank(&blanked) {
        app.sleep();
    } else {
        // Something on the panel before the first sample, then the sample.
        if !warm_up(&mut app, &mut terminal, &paint, splash_for)? {
            return Ok(());
        }
        draw(&mut app, &mut terminal)?;
    }

    loop {
        let mut now = Instant::now();
        if app.asleep {
            // Panel is blanked: no timers, no sampling. Wait for a key (which
            // also unblanks the console) or poll the backlight slowly in case
            // something else woke it.
            if event::poll(app.cfg.sleep_poll)? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        // Ctrl-C / q still quit while asleep (useful over ssh).
                        if app.cfg.action_for(&k) == Some(config::Action::Quit) {
                            return Ok(());
                        }
                        if blanked() {
                            // This is the wake key: it only wakes. Still log
                            // it, so the key log shows which button woke the
                            // panel rather than swallowing it silently.
                            wake_panel();
                            wait_unblank(&blanked);
                            app.wake(Instant::now());
                            app.note_key(&k);
                            draw(&mut app, &mut terminal)?;
                        } else {
                            // The panel is already on (woken by something
                            // else, or by an earlier key): a real action.
                            app.wake(Instant::now());
                            if app.on_key(&k, Instant::now()) == Outcome::Quit {
                                return Ok(());
                            }
                            draw(&mut app, &mut terminal)?;
                        }
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            } else if !blanked() {
                app.wake(Instant::now());
                draw(&mut app, &mut terminal)?;
            }
            continue;
        }

        if blanked() {
            app.sleep();
            continue;
        }

        if app.until_due(now).is_zero() {
            app.refresh(now);
            draw(&mut app, &mut terminal)?;
            now = Instant::now();
        }
        // A screen's background work (the sys probe, a command it ran) shows
        // up as soon as it lands, not at the next refresh.
        if app.poll() {
            draw(&mut app, &mut terminal)?;
        }
        // Wake at least once a second to notice the blanker promptly, and
        // often while background work is in flight.
        let mut timeout = app.until_due(now).min(Duration::from_secs(1));
        if app.waiting() {
            timeout = timeout.min(BACKGROUND_POLL);
        }
        if !event::poll(timeout)? {
            continue;
        }
        match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if blanked() {
                    // The blanker fired since our last check: this key only wakes.
                    app.sleep();
                    wake_panel();
                    wait_unblank(&blanked);
                    app.wake(Instant::now());
                    app.note_key(&k);
                    draw(&mut app, &mut terminal)?;
                    continue;
                }
                match app.on_key(&k, Instant::now()) {
                    Outcome::Quit => return Ok(()),
                    Outcome::Redraw => draw(&mut app, &mut terminal)?,
                }
            }
            Event::Resize(_, _) => draw(&mut app, &mut terminal)?,
            _ => {}
        }
    }
}

/// Show the startup frame while the first two samples are taken. CPU
/// percentages and network rates are differences between samples, so without
/// this the first real frame would be a screen full of `n/a`.
///
/// Returns false if the user quit during it. Any other key cuts it short.
fn warm_up(
    app: &mut App,
    terminal: &mut Term,
    paint: &impl Fn(&mut Term, &mut dyn FnMut(usize, usize) -> Vec<Line<'static>>) -> io::Result<()>,
    total: Duration,
) -> io::Result<bool> {
    paint(terminal, &mut |w, h| splash::frame(w, h, 0.0))?;
    app.refresh(Instant::now());
    if !total.is_zero() {
        let step = total / SPLASH_FRAMES;
        for i in 1..=SPLASH_FRAMES {
            let frac = i as f64 / SPLASH_FRAMES as f64;
            paint(terminal, &mut |w, h| splash::frame(w, h, frac))?;
            if event::poll(step)? {
                if let Event::Key(k) = event::read()? {
                    if k.kind == KeyEventKind::Press {
                        if app.cfg.action_for(&k) == Some(config::Action::Quit) {
                            return Ok(false);
                        }
                        app.note_key(&k);
                        break;
                    }
                }
            }
        }
    }
    app.refresh(Instant::now());
    Ok(true)
}
