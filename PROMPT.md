# pibox-screen — Rust status display for the 1.44" LCD hat

Build, from scratch, a small Rust TUI program (`pibox-screen`) that shows system status on
the 128×128 LCD hat of my Raspberry Pi ("pibox") and is driven by the hat's buttons.

## Read first

`hardware-specs/hat-lcd-144.md` and `hardware-specs/pibox-lcd.md` are the source of truth
for the hardware and the existing console setup. Read both before writing any code. They
are personal notes: **never commit them** (gitignore the whole `hardware-specs/` folder).

Key facts from them, so the design starts from the right place:

- The panel is already a **Linux console**: `tty1`, `fb1` (`panel-mipi-dbi`), Tom Thumb
  4×6 font, so the usable area is **32 columns × 21 rows** of text. The font is a 256-glyph
  PSF built from Tom Thumb: **assume ASCII only**. No box-drawing or block characters
  unless you verify them on the panel first.
- `lcd-console.service` runs `screen -xRR -S lcd` as user `pi` on `tty1`
  (`TERM=linux`). The app must run **inside that screen session** as a window, not on the
  raw framebuffer and not as a separate getty. Anyone can watch or drive it over ssh with
  `screen -x lcd`, and dump it with `screen -S lcd -X hardcopy /tmp/lcd.txt`.
- **Sleep is owned by the kernel console blanker** (`setterm --blank 2` → backlight
  `bl_power` = 4 after 2 minutes). Any keypress on the console unblanks it. The app must
  not fight this: it follows it.
- Buttons are GPIO lines. Waveshare mapping (verify against the wiki / notes):
  joystick UP=6, DOWN=19, LEFT=5, RIGHT=26, PRESS=13; KEY1=21, KEY2=20, KEY3=16.
  KEY1 is already a `gpio-key` (keycode 183 / F13) in `/boot/firmware/config.txt`. Once a
  `gpio-key` overlay claims a line, userspace GPIO access to it fails with "Device or
  resource busy", so **do not use libgpiod/sysfs GPIO for buttons**.

## Design decisions (follow these)

1. **Input = keyboard events.** Expose every hat button as a `gpio-key` with a keycode
   that a terminal emits unambiguously (e.g. joystick → KEY_UP/DOWN/LEFT/RIGHT/ENTER,
   KEY1-3 → F1/F2/F3, or whatever keeps the existing F13 wake working). The app reads them
   as normal key events from stdin through `screen`. Benefits: every button wakes the
   console, buttons work identically from ssh, and no GPIO code is needed.
2. **Rendering = terminal.** `ratatui` + `crossterm` on a 32×21 grid, ASCII only, no
   colours required (keep it readable on a 128 px panel: short labels, no borders eating
   columns). Handle resize: `screen` can shrink the window when a smaller client attaches.
3. **Follow the console's sleep.** Each tick, read
   `/sys/class/backlight/backlight_gpio/bl_power`. When it reads `4` (blanked): stop all
   timers, drop sampled data, and block on stdin (with a slow ~10 s poll of `bl_power` in
   case something else unblanks the panel). When a key arrives or `bl_power` returns to
   `0`: redraw immediately. The key that wakes the panel only wakes it; it is not
   dispatched as navigation.
4. **Minimal footprint.** No async runtime, no `tokio`, no `sysinfo` crate. Read `/proc`
   and `/sys` directly with `std`; `libc` is fine for `getifaddrs`/`statvfs`. One thread.
   Refresh at 1 s on the usage screen, 5 s elsewhere, nothing while asleep. Release profile:
   `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
   Targets: binary ≤ 2 MB, RSS ≤ 5 MB on the Pi, ~0 % CPU while asleep, < 1 % while active.
5. **Robust.** Never panic on a missing file or interface; show `n/a`. Exit cleanly on
   SIGTERM/SIGHUP and restore the terminal. If the app dies, `screen` must not lose the
   window silently (configure `zombie` or a restart wrapper).

## Screens (cycle with KEY1 = previous, KEY2 = next, or joystick LEFT/RIGHT)

Every screen has a 1-line header `<name>  <n>/3` and uses the remaining 20 rows.
Joystick PRESS = force refresh. KEY3 = screen-specific action. Joystick UP/DOWN = scroll
where there is a list.

1. **Info** — hostname, model (`/proc/device-tree/model`), OS (`/etc/os-release`), kernel,
   local date/time, uptime (`/proc/uptime`, as `3d 04:12`), load averages, CPU temperature
   (`/sys/class/thermal/thermal_zone0/temp`), throttled flags if readable without exec
   (`/sys/devices/platform/soc/soc:firmware/get_throttled`), app version.
2. **Network** — per interface (skip `lo`): name, state, IPv4, RX/TX rate (from two
   `/proc/net/dev` samples) and totals; default gateway (`/proc/net/route`); DNS from
   `/etc/resolv.conf`; wifi signal from `/proc/net/wireless`. SSID is only available by
   exec (`iw`/`wpa_cli`): fetch it once when the screen is entered, not every tick.
   KEY3 toggles between rates and totals.
3. **Usage** (top/btop-like) — CPU total + per core % with text bars (`[####....] 42%`),
   memory and swap used/total, root disk used/total, top processes by CPU from
   `/proc/<pid>/stat` sampled between ticks (name, CPU %, RSS). KEY3 toggles sort by
   CPU/MEM. UP/DOWN scrolls the process list.

## Build & deploy

- Confirm the target first: `ssh pibox uname -m` (`armv7l` → `armv7-unknown-linux-musleabihf`,
  `armv6l` → `arm-unknown-linux-musleabihf`). Static musl so glibc versions never matter.
  Cross-compile from this Mac with `cargo-zigbuild` or `cross`; add a `Makefile`/`just`
  recipe for `build`, `deploy` (scp to `/usr/local/bin/pibox-screen` on `pibox`), and
  `panel` (dump the LCD contents via `screen -X hardcopy` for checking).
- Make the app runnable on macOS for development: Linux data sources behind
  `#[cfg(target_os = "linux")]`, a fake provider elsewhere, and a `--size 32x21` flag so
  I can preview it in a terminal. Add `--once` to print one rendered frame as plain text
  (useful for tests and for you to verify layout without the hardware).
- Add unit tests for the `/proc` parsers using captured sample files.

## Running inside the screen session at boot

Prepare everything under `deploy/` with an `install.sh`:

- a screenrc for the `lcd` session that opens window 0 as `pibox-screen` and window 1 as a
  plain shell, and a systemd drop-in for `lcd-console.service` that passes it
  (`screen -xRR -S lcd -c <that screenrc>`);
- the extra `dtoverlay=gpio-key,...` lines for `/boot/firmware/config.txt`;
- optionally a `~/.pibox-screen.toml` for keymap/refresh intervals.

These touch system files on the Pi: **show me the exact files and commands, and wait for
my explicit yes before applying them on `pibox`.** Back up every file you change there.

## Process

- `git init` here, sensible `.gitignore` (`target/`, `hardware-specs/`), commit at each
  milestone with clear messages: scaffold + CI-less build → UI shell + navigation →
  each screen → sleep/wake → deploy tooling. Don't commit build artefacts.
- Work incrementally and verify on the real device: deploy, check the panel with
  `screen -S lcd -X hardcopy`, measure RSS/CPU with `ps -o rss,pcpu -C pibox-screen`
  while active and while blanked, and report the numbers.
- Keep a short `README.md`: what it is, button map, how to build, deploy, and attach.
