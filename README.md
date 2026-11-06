# pibox-screen

System status on the 1.44" LCD hat (128x128, 32x21 characters) of the Raspberry Pi
"pibox", driven by the hat's buttons. A small static Rust binary (ratatui + crossterm)
that runs as window 0 of the `lcd` GNU screen session on `tty1`, so it can be watched
and driven over ssh with `screen -x lcd`.

## Screens

| # | Name | Shows | KEY3 |
|---|------|-------|------|
| 1 | Info | hostname, model, OS, kernel, date/time, uptime, load, CPU temp, under-voltage, throttle bits, app version | - |
| 2 | Network | per interface: state, IPv4, rx/tx; gateway, DNS, wifi signal + SSID | rates / totals |
| 3 | Usage | CPU total + per core bars, memory, swap, root disk, process list | sort by cpu / mem |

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

The map lives in `~/.pibox-screen.toml` (see `deploy/pibox-screen.toml`).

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
make build      # target/cross/armv7-unknown-linux-musleabihf/release/pibox-screen
make deploy     # scp + install to pibox:/usr/local/bin/pibox-screen
make panel      # dump what the LCD shows (screen -X hardcopy)
make stats      # RSS, CPU and bl_power on the Pi
make test       # unit tests (parsers against tests/fixtures/)
make run        # preview in this terminal on a 32x21 grid (fake data on macOS)
make once       # print one frame as text
```

`HOST`, `SSHUSER` and `TARGET` can be overridden on the make command line.

## Install on the Pi

`deploy/` holds everything that touches system files; `make install` copies it over and
runs `deploy/install.sh` (which backs up every file it changes). `make install-dry-run`
prints what would happen.

- `screenrc` -> `/etc/pibox-screen/screenrc`: window 0 = `pibox-screen-run`, window 1 = shell, `zombie kr`
- `pibox-screen-run` -> `/usr/local/bin/`: restarts the app after a crash, logs to `/tmp/pibox-screen.log`
- `lcd-console-override.conf` -> `/etc/systemd/system/lcd-console.service.d/pibox-screen.conf`: `screen -xRR -S lcd -c /etc/pibox-screen/screenrc`
- `config.txt.snippet` -> appended to `/boot/firmware/config.txt`: the `gpio-key` overlays (reboot)
- `pibox-screen.toml` -> `~pi/.pibox-screen.toml` (only if absent)

Then `sudo systemctl restart lcd-console` and, for the new buttons, a reboot.

## Attach from ssh

```sh
screen -x lcd                                   # watch / drive the panel (C-a 1 = shell window)
screen -S lcd -X hardcopy /tmp/lcd.txt; cat /tmp/lcd.txt
```

## Running on macOS

Linux data sources live behind `#[cfg(target_os = "linux")]`; elsewhere a fake provider
feeds the same screens. `pibox-screen --size 32x21` previews the grid, `--once` prints a
frame, `--screen N` picks the screen, `--bl-power FILE` points the sleep logic at any
file (write `4` into it to simulate the blanker).
