# lcdtop: build on the Mac, run on the Pi.
#
#   make build            cross-compile a static armv7 musl binary (Docker + cargo-zigbuild)
#   make deploy           copy it to pibox:~/.local/bin/lcdtop (no root)
#   make panel            dump what the LCD currently shows
#   make stats            RSS / CPU of the running app, backlight state, last log lines
#   make test             unit tests (native)
#   make run              preview in this terminal on a 32x21 grid
#   make once             print one frame as text
#   make install          copy deploy/ to the Pi and run install.sh as pi
#                         (~/.screenrc, ~/.local/bin/lcdtop-run, ~/.lcdtop.toml)
#   make install-system   the one root step: gpio-key overlays in /boot/firmware/config.txt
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

.PHONY: build image deploy panel stats test run once install install-dry-run install-system install-system-dry-run release update clean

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
