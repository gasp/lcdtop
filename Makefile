# pibox-screen: build on the Mac, run on the Pi.
#
#   make build     cross-compile a static armv7 musl binary (Docker + cargo-zigbuild)
#   make deploy    copy it to pibox:/usr/local/bin/pibox-screen
#   make panel     dump what the LCD currently shows
#   make stats     RSS / CPU of the running app and the backlight state
#   make test      unit tests (native)
#   make run       preview in this terminal on a 32x21 grid
#   make once      print one frame as text
#   make install   copy deploy/ to the Pi and run install.sh (asks for confirmation there)

HOST    ?= pibox
SSHUSER ?= pi
TARGET  ?= armv7-unknown-linux-musleabihf
IMAGE   ?= pibox-screen-cross
BIN      = target/cross/$(TARGET)/release/pibox-screen
SSH      = ssh $(SSHUSER)@$(HOST)

.PHONY: build image deploy panel stats test run once install install-dry-run clean

image:
	docker image inspect $(IMAGE) >/dev/null 2>&1 || docker build -t $(IMAGE) docker/

build: image
	docker run --rm -v "$(CURDIR)":/io -w /io \
	  -v pibox-screen-cargo-registry:/usr/local/cargo/registry \
	  -e CARGO_TARGET_DIR=/io/target/cross \
	  $(IMAGE) cargo zigbuild --release --target $(TARGET)
	@ls -la $(BIN)

deploy: build
	scp -q $(BIN) $(SSHUSER)@$(HOST):/tmp/pibox-screen.new
	$(SSH) 'sudo install -m 755 /tmp/pibox-screen.new /usr/local/bin/pibox-screen && rm /tmp/pibox-screen.new && /usr/local/bin/pibox-screen --version'

panel:
	$(SSH) 'screen -S lcd -X hardcopy /tmp/lcd.txt && sleep 0.3 && cat /tmp/lcd.txt'

stats:
	$(SSH) 'ps -o pid,rss,pcpu,etime,comm -C pibox-screen; echo "bl_power=$$(cat /sys/class/backlight/backlight_gpio/bl_power)"'

test:
	cargo test

run:
	cargo run -- --size 32x21

once:
	cargo run -q -- --once

install:
	scp -q -r deploy $(SSHUSER)@$(HOST):/tmp/pibox-screen-deploy
	$(SSH) 'sudo /tmp/pibox-screen-deploy/install.sh'

install-dry-run:
	scp -q -r deploy $(SSHUSER)@$(HOST):/tmp/pibox-screen-deploy
	$(SSH) 'sudo /tmp/pibox-screen-deploy/install.sh --dry-run'

clean:
	cargo clean
