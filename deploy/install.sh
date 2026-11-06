#!/bin/sh
# Install the pibox-screen system pieces on the Pi. Run as root on pibox:
#   sudo ./install.sh [--dry-run]
# Every file that is changed is backed up next to itself as <file>.bak-<timestamp>.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
DRY=0
[ "${1:-}" = "--dry-run" ] && DRY=1
STAMP=$(date +%Y%m%d-%H%M%S)
PI_HOME=/home/pi

run() {
    echo "+ $*"
    [ "$DRY" -eq 1 ] || "$@"
}

backup() {
    if [ -e "$1" ]; then
        run cp -p "$1" "$1.bak-$STAMP"
    fi
}

# Install $1 to $2 (with mode $3) unless identical.
put() {
    src=$1 dst=$2 mode=$3
    if [ -e "$dst" ] && cmp -s "$src" "$dst"; then
        echo "= $dst unchanged"
        return
    fi
    backup "$dst"
    run install -D -m "$mode" "$src" "$dst"
}

echo "## 1. button overlays in /boot/firmware/config.txt"
CFG=/boot/firmware/config.txt
if grep -q 'label=lcdkey2' "$CFG"; then
    echo "= $CFG already has the pibox-screen overlays"
else
    backup "$CFG"
    echo "+ append deploy/config.txt.snippet to $CFG"
    if [ "$DRY" -eq 1 ]; then
        sed 's/^/    /' "$HERE/config.txt.snippet"
    else
        { echo; cat "$HERE/config.txt.snippet"; } >> "$CFG"
    fi
    NEED_REBOOT=1
fi

echo "## 2. screenrc for the lcd session"
put "$HERE/screenrc" /etc/pibox-screen/screenrc 644

echo "## 3. restart wrapper"
put "$HERE/pibox-screen-run" /usr/local/bin/pibox-screen-run 755

echo "## 4. systemd drop-in for lcd-console.service"
put "$HERE/lcd-console-override.conf" /etc/systemd/system/lcd-console.service.d/pibox-screen.conf 644
run systemctl daemon-reload

echo "## 5. user config (only if absent)"
if [ -e "$PI_HOME/.pibox-screen.toml" ]; then
    echo "= $PI_HOME/.pibox-screen.toml exists, left alone"
else
    run install -m 644 -o pi -g pi "$HERE/pibox-screen.toml" "$PI_HOME/.pibox-screen.toml"
fi

echo "## done"
[ -x /usr/local/bin/pibox-screen ] || echo "NOTE: /usr/local/bin/pibox-screen is missing, run 'make deploy' first"
echo "Restart the LCD session to pick up the screenrc:  sudo systemctl restart lcd-console"
[ "${NEED_REBOOT:-0}" -eq 1 ] && echo "Reboot for the new gpio-key overlays:            sudo systemctl reboot"
exit 0
