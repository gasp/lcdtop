# lcdtop

System status on the 1.44" LCD hat (128x128, 32x21 characters) of the Raspberry Pi
"pibox", driven by the hat's buttons. A small static Rust binary (ratatui + crossterm)
that runs as window 0 of the `lcd` GNU screen session on `tty1`, so it can be watched
and driven over ssh with `screen -x lcd`.

## Layout

Every frame is a top bar, the current screen, and a menu on the bottom row whose
current entry is highlighted:

```
lcdtop pibox           09:54:24     <- app, host, clock
 cpu                        50%     <- section band: title and headline value
[##############              ]      <- total CPU, green -> yellow -> red
                       #            \
            #       # ##             | 32 s of CPU history, four rows,
      #  # ##  #  ####### #          | newest sample on the right
   ####################### ###      /
0[###  ]1[#    ]2[##   ]3[#    ]    <- per-core bars
 mem                  226M/921M
mem [#####           ]  25%
swp [                ]   0%
dsk [#########       ] 438G/460G
 proc              cpu%*     rss
systemd              45.8    4.7M
...
 info  net  usage      k3 by cpu    <- menu, current entry highlighted
```

The panel's Tom Thumb 4x6 console font has no box-drawing or block glyphs, so
nothing is drawn with them: bars and graphs are spaces carrying a background
colour, which needs no glyph at all. Only the eight ANSI colours and BOLD are
used — the Linux framebuffer console has no bright backgrounds and no dim.

## Screens

| # | Menu | Shows | KEY3 |
|---|------|-------|------|
| 1 | `info` | host, model, OS, kernel, date, uptime; temperature and load meters, under-voltage, throttle bits; the key log | show / hide the key log |
| 2 | `net` | a band per interface with rx/tx meters scaled to the fastest rate seen, wifi signal + SSID; gateway and DNS | rates / totals |
| 3 | `usage` | CPU meter, 32 s history graph, per-core bars, memory, swap, root disk, process list | sort by cpu / mem |

Interfaces are ordered by usefulness: running and addressed first. `lo` never
appears — `/proc/net/dev` parsing skips it.

### The key log

The hat buttons arrive as ordinary keyboard keys, so when a button does nothing
the question is always "did a key arrive at all, and which one?". The bottom of
the Info screen answers both: every press is listed newest first, with the
action it resolved to, repeats collapsed into `x3`, and a running total.

```
 keys                 7 pressed
F13       next          x3
Up        up
F16       unbound
```

`unbound` in yellow means the key reached the app but no binding matched — add
it under `[keys]` in `~/.lcdtop.toml`, spelled exactly as the log prints it.
Nothing at all means the key never arrived: check the `gpio-key` overlay.
Keys that only wake the panel are logged too, so a wake press is visible rather
than silently swallowed. KEY3 hides the log.

## Buttons

Every button is a keyboard key (`gpio-key` overlays), so the same keys work from ssh.

| Button | Key | Action |
|--------|-----|--------|
| KEY1 | F13 (F1 from a keyboard) | next screen |
| KEY2 | - | unused: the button is broken on this hat |
| KEY3 | F15 (F3) | screen action: rates/totals, cpu/mem sort |
| joystick left / right | Left / Right | previous / next screen |
| joystick up / down | Up / Down | scroll (process list, long screens) |
| joystick press | Enter | refresh now |
| ssh only | h j k l t r, Tab | same as above; `q` or Ctrl-C quits |

The map lives in `~/.lcdtop.toml` (see `deploy/lcdtop.toml`).

### The panel is mounted upside down

The LCD sits 180 degrees from the board, so the joystick's physical axes run
opposite to what you read on screen: the switch Waveshare calls UP (gpio 6) is
at the *bottom* of the picture, and pressing left used to move right.

That is fixed once, in the `gpio-key` overlays (`deploy/config.txt.snippet`),
by swapping the keycodes on both axes -- gpio 6 reports `Down`, gpio 19 `Up`,
gpio 5 `Right`, gpio 26 `Left`. The kernel then reports the direction you see,
so everything downstream agrees: lcdtop, the shell in window 1, and arrow keys
typed over ssh all mean the same thing. Nothing in the app knows about it.

Undo the swap in the snippet and re-run `make install-system` if the display is
ever rotated in hardware (the `hardware-specs` notes cover why fbcon rotation
does not work on this panel). The block is delimited by `# >>> lcdtop buttons`
markers, so re-running replaces it instead of appending a second copy.

## Startup

Reading the binary off the SD card and taking the first two `/proc` samples is
slow enough to read as a blank panel, so nothing waits for it:

1. `lcdtop-run` paints the startup frame from the shell, before the binary is
   even loaded.
2. `lcdtop` draws the same frame as its very first act, then samples, then
   fills the bar over `[startup] splash` seconds (0.7 by default) while it
   takes the second sample.
3. The first real frame therefore shows actual CPU percentages and rates
   instead of a screen full of `n/a`.

Any button cuts the startup frame short; `q` during it quits. `--no-splash`
skips it. `splash::frame` in `src/splash.rs` and `splash()` in
`deploy/lcdtop-run` draw the same thing and need to stay in step.

## Sleep

Sleep belongs to the kernel console blanker (`setterm --blank 2` on tty1, backlight
`bl_power` = 4). The app follows it: when `bl_power` reads 4 it stops all timers, drops
its rate samples and blocks on stdin, checking `bl_power` every 10 s. A hat button
unblanks the console by itself; a key that arrives over ssh makes the app write
`ESC [ 13 ]` to `/dev/tty1` so the panel wakes the same way. The key that wakes the
panel only wakes it, it is not dispatched.

## Build and deploy (from the Mac)

The Pi is `armv7l`, so the target is `armv7-unknown-linux-musleabihf` (static musl,
no glibc dependency). Cross-compilation runs in Docker with `cargo-zigbuild`; no Rust
target or zig needs to be installed on the Mac.

```sh
make build      # target/cross/armv7-unknown-linux-musleabihf/release/lcdtop
make deploy     # scp to pibox:~/.local/bin/lcdtop (no root)
make panel      # dump what the LCD shows (screen -X hardcopy)
make stats      # RSS, CPU and bl_power on the Pi
make test       # unit tests (parsers against tests/fixtures/)
make run        # preview in this terminal on a 32x21 grid (fake data on macOS)
make once       # print one frame as text
```

`HOST`, `SSHUSER` and `TARGET` can be overridden on the make command line.

## Install on the Pi

Nothing outside the `pi` home directory is touched, except the button overlays.
`make install` copies `deploy/` over and runs `install.sh` as `pi` (every file it
replaces is backed up as `<file>.bak-<timestamp>`; `make install-dry-run` only prints):

- `screenrc` -> `~/.screenrc`: `lcd-console.service` runs `screen -xRR -S lcd` as `pi`,
  so this makes window 0 = `lcdtop-run`, window 1 = shell, with `zombie kr`
- `lcdtop-run` -> `~/.local/bin/`: restarts the app after a crash, logs to
  `$XDG_RUNTIME_DIR/lcdtop.log`
- `lcdtop.toml` -> `~/.lcdtop.toml` (only if absent)
- `lcdctl` -> `~/lcdctl`: shell control of the panel, see [Scripting the panel](#scripting-the-panel-lcdctl)

Then `screen -S lcd -X quit`: the service recreates the session within 2 s with the
new screenrc.

The joystick and KEY3 need `gpio-key` overlays, which live in `/boot/firmware/config.txt`
(root, reboot): `make install-system` backs the file up and writes
`deploy/config.txt.snippet` into it, replacing any earlier copy of the block. Without
it only KEY1 works (it is already an overlay).

## Releases and updating from the Pi

Pushing a tag `vX.Y.Z` makes the `release` workflow build the static armv7 binary and
attach it (plus a sha256) to a GitHub release. `lcdtop-update` (installed by
`install.sh`) pulls that release down on the Pi itself, checks the hash, writes it into
`~/.local/bin` and restarts the running app, so updating needs no cross-build:

```sh
make release V=0.2.0    # bump Cargo.toml, commit, tag v0.2.0, push -> CI builds
make update             # ask the Pi to fetch and install it
```

Typed into a shell on the Pi, `lcdtop-update` works on its own -- `~/.local/bin` is on
PATH there. Over ssh it needs the path: `ssh pi@pibox .local/bin/lcdtop-update`.
A tag argument pins a version (`lcdtop-update v0.2.0`).

`ci` runs `cargo test` on every push.

## Attach from ssh

Each `screen -x` display has its own current window, so an attached ssh session
can sit on the shell while the panel shows the status screen. `C-a 0` puts your
display back on the status window; `-p 0` makes `hardcopy` dump the panel's one
regardless of where your display is.

```sh
screen -x lcd                                   # watch / drive the panel (C-a 1 = shell window)
screen -S lcd -p 0 -X hardcopy /tmp/lcd.txt; cat /tmp/lcd.txt   # -p 0 = the status window
```

## Scripting the panel (`lcdctl`)

`~/lcdctl` (from `deploy/lcdctl`) wraps the above so the panel can be driven from a
script or over `ssh pi@pibox ~/lcdctl ...`. A "button press" is a key stuffed into
window 0 with `screen -X stuff`; reading the panel is `hardcopy -p 0`.

```
lcdctl status            service, panel on/off, current screen
lcdctl show              text dump of what the panel shows
lcdctl on | off          wake / blank now (off uses sudo; any button wakes it)
lcdctl timeout <min>     idle time before blanking (0 = never)
lcdctl screen info|net|usage|1-3
lcdctl next|prev|toggle|up|down|refresh
lcdctl key <chars>       raw keys to lcdtop
lcdctl restart           restart lcdtop (lcdtop-run respawns it)
```

- **Jumping to a screen:** lcdtop has no "go to screen N" key, so `screen` reads the
  current one from the menu's KEY3 hint (`keys`/`no keys` = info, `rates`/`totals` =
  net, `by cpu`/`by mem` = usage) and presses `l` the right number of times. If the menu
  cannot be read, it restarts lcdtop, which always starts on info. Keep the hints
  distinct if screens are added, and add the new screen to `SCREENS` in the script.
- **Waking:** every key command wakes the panel first, since a key sent to a blanked
  panel only wakes it and is not dispatched. `ESC [ 13 ]` to `/dev/tty1` undoes the
  idle blanker, but **not** a forced blank (`lcdctl off`). That needs the TIOCLINUX
  poke (`setterm --blank poke < /dev/tty1`), which is root-only from outside tty1, so
  `lcdctl` falls back to `sudo -n` for it.
- **Waiting for the redraw:** lighting the backlight is not enough. A blanked lcdtop
  blocks on stdin and only re-reads `bl_power` every `refresh.sleep_poll` seconds, and
  one that *started* blanked never drew a frame at all, so the window `hardcopy` reads
  still holds `lcdtop-run`'s loading screen. `wake` therefore sends `r` -- which breaks
  the wait at once and is only a refresh -- then blocks until the menu is readable.
  Without that, `screen` would read the current screen as unknown and restart lcdtop
  to get back to a known one.
- **`off`:** `setterm --blank force` issues its ioctl on **stdin**, so tty1 must be
  both stdin and stdout (`< /dev/tty1 > /dev/tty1`); without that it fails with
  `Inappropriate ioctl for device`.
- `timeout` writes `ESC [ 9 ; n ]` to tty1 (no root). It lasts until the next
  `lcd-console` restart, which sets `LCD_BLANK_MIN` again.
- `restart` resets in-memory state (key log, sort order, current screen).

## Running on macOS

Linux data sources live behind `#[cfg(target_os = "linux")]`; elsewhere a fake provider
feeds the same screens. `lcdtop --size 32x21` previews the grid, `--once` prints a
frame as plain text, `--screen N` picks the screen, `--bl-power FILE` points the sleep
logic at any file (write `4` into it to simulate the blanker).
