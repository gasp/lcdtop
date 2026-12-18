# lcdtop: build on the Mac, run on the Pi.
#
#   make build            cross-compile a static armv7 musl binary (Docker + cargo-zigbuild)
#   make deploy           copy it to pibox:~/.local/bin/lcdtop (no root)
#   make panel            dump what the LCD currently shows
#   make stats            RSS / CPU of the running app, backlight state, last log lines
#   make test             unit tests (native)
#   make run              preview in this terminal on a 32x21 grid
#   make once             print one frame as text
#   make shots            every screen and sys dialog as .txt + index.html in shots/ (fake data)
#   make shots-pi         the same from the Pi's deployed binary, real data, in shots-pi/
#   make install          copy deploy/ to the Pi and run install.sh as pi
#                         (~/.screenrc, ~/.local/bin/lcdtop-run, ~/.lcdtop.toml)
#   make install-system   the root steps: gpio-key overlays in /boot/firmware/config.txt,
#                         polkit rule (power off, reboot, network, ssh/http) and udev rule
#                         (backlight) for the sys screen
#   make check-perms      whether pi may run the sys screen's actions, and whether a
#                         reboot brings ssh, http and the network back (changes nothing)
#   *-dry-run             same, printing what would change

HOST    ?= pibox
SSHUSER ?= pi
TARGET  ?= armv7-unknown-linux-musleabihf
IMAGE   ?= lcdtop-cross
BIN      = target/cross/$(TARGET)/release/lcdtop
SSH      = ssh $(SSHUSER)@$(HOST)
DEPLOY   = /tmp/lcdtop-deploy
# tar pipe rather than scp -r: scp nests into an existing directory
COPY_DEPLOY = COPYFILE_DISABLE=1 tar -C deploy --no-xattrs -cf - . | $(SSH) 'mkdir -p $(DEPLOY) && tar xf - -C $(DEPLOY)'

.PHONY: build image deploy panel stats test run once shots shots-pi install install-dry-run install-system install-system-dry-run check-perms check-polkit release update clean

image:
	docker image inspect $(IMAGE) >/dev/null 2>&1 || docker build -t $(IMAGE) docker/

build: image
	docker run --rm -v "$(CURDIR)":/io -w /io \
	  -v lcdtop-cargo-registry:/usr/local/cargo/registry \
	  -e CARGO_TARGET_DIR=/io/target/cross \
	  $(IMAGE) cargo zigbuild --release --target $(TARGET)
	@ls -la $(BIN)

deploy: build
	$(SSH) 'mkdir -p ~/.local/bin'
	scp -q $(BIN) $(SSHUSER)@$(HOST):.local/bin/lcdtop.new
	$(SSH) 'mv ~/.local/bin/lcdtop.new ~/.local/bin/lcdtop && ~/.local/bin/lcdtop --version'

# -p 0 names the status window: without it hardcopy dumps whatever window the
# most recent display is on, which is the shell as soon as someone `screen -x`es.
panel:
	$(SSH) 'screen -S lcd -p 0 -X hardcopy /tmp/lcd.txt && sleep 0.3 && cat /tmp/lcd.txt'

stats:
	$(SSH) 'ps -o pid,rss,pcpu,etime,comm -C lcdtop; echo "bl_power=$$(cat /sys/class/backlight/backlight_gpio/bl_power)"; tail -3 "$${XDG_RUNTIME_DIR:-/tmp}/lcdtop.log" 2>/dev/null'

test:
	cargo test

run:
	cargo run -- --size 32x21

once:
	cargo run -q -- --once

shots:
	cargo build -q
	tools/shots.sh shots

shots-pi:
	tools/shots.sh shots-pi $(SSH) .local/bin/lcdtop

install:
	$(COPY_DEPLOY)
	$(SSH) '$(DEPLOY)/install.sh'

install-dry-run:
	$(COPY_DEPLOY)
	$(SSH) '$(DEPLOY)/install.sh --dry-run'

install-system:
	$(COPY_DEPLOY)
	$(SSH) 'sudo $(DEPLOY)/install.sh --system'

install-system-dry-run:
	$(COPY_DEPLOY)
	$(SSH) 'sudo $(DEPLOY)/install.sh --system --dry-run'

# What the sys screen needs, checked as pi. pkcheck exits 0 only if the action
# is granted without asking. polkit takes --detail (which unit, which verb)
# only from root, so that check runs pkcheck through sudo, still about pi's shell.
check-perms:
	@rc=0; $(MAKE) -s check-polkit || rc=1; \
	  echo "after a reboot:"; $(SSH) sh -s < deploy/boot-check.sh || rc=1; exit $$rc

check-polkit:
	$(SSH) 'ok=0; \
	  for a in org.freedesktop.login1.power-off org.freedesktop.NetworkManager.network-control; do \
	    if pkcheck --action-id $$a --process $$$$ >/dev/null 2>&1; then echo "yes  $$a"; else echo "NO   $$a"; ok=1; fi; \
	  done; \
	  if sudo -n pkcheck --action-id org.freedesktop.systemd1.manage-units --process $$$$ --detail unit ssh.service --detail verb stop >/dev/null 2>&1; \
	    then echo "yes  manage-units ssh.service stop"; else echo "NO   manage-units ssh.service stop"; ok=1; fi; \
	  if test -w /sys/class/backlight/backlight_gpio/bl_power; then echo "yes  bl_power writable"; else echo "NO   bl_power writable"; ok=1; fi; \
	  [ $$ok = 0 ] || echo "fix: make install-system"; exit $$ok'

clean:
	cargo clean

# make release V=0.2.0: set the version, commit, tag and push; CI builds the release.
release:
	@test -n "$(V)" || { echo "usage: make release V=X.Y.Z"; exit 2; }
	sed -i '' 's/^version = ".*"/version = "$(V)"/' Cargo.toml
	cargo check -q
	git add Cargo.toml Cargo.lock
	git commit -m "Release v$(V)"
	git tag -a v$(V) -m "v$(V)"
	git push origin main v$(V)

# make update: have the Pi pull the latest GitHub release and restart.
update:
	$(SSH) '~/.local/bin/lcdtop-update'
