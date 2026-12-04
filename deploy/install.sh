#!/bin/sh
# Set up lcdtop for the current user (pi) on the Pi. No root needed:
#   ./install.sh [--dry-run]
# Everything goes into $HOME; changed files are backed up as <file>.bak-<timestamp>.
#
# The one system change, the gpio-key overlays for the joystick and KEY3 in
# /boot/firmware/config.txt, is separate and needs root:
#   sudo ./install.sh --system [--dry-run]
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
DRY=0
SYSTEM=0
for a in "$@"; do
    case "$a" in
        --dry-run) DRY=1 ;;
        --system) SYSTEM=1 ;;
        *) echo "usage: $0 [--dry-run] [--system]" >&2; exit 2 ;;
    esac
done
STAMP=$(date +%Y%m%d-%H%M%S)

run() {
    echo "+ $*"
    [ "$DRY" -eq 1 ] || "$@"
}

backup() {
    if [ -e "$1" ]; then
        run cp -p "$1" "$1.bak-$STAMP"
    fi
}

# Install $1 to $2 (mode $3) unless identical.
put() {
    src=$1 dst=$2 mode=$3
    if [ -e "$dst" ] && cmp -s "$src" "$dst"; then
        echo "= $dst unchanged"
        return
    fi
    backup "$dst"
    run install -D -m "$mode" "$src" "$dst"
}

if [ "$SYSTEM" -eq 1 ]; then
    CFG=/boot/firmware/config.txt
    echo "## gpio-key overlays in $CFG (root)"
    # The block is delimited by markers so it can be replaced, not just added:
    # the keycodes change when the panel is remounted. The first version
    # shipped without markers, so that one is matched by its comment header
    # and its last overlay line instead.
    STRIP="/^# >>> lcdtop buttons >>>$/,/^# <<< lcdtop buttons <<<$/d
/^# lcdtop: expose every button/,/label=lcdpress$/d"
    if [ "$(sed -n '/^# >>> lcdtop buttons >>>$/,/^# <<< lcdtop buttons <<<$/p' "$CFG")" \
       = "$(cat "$HERE/config.txt.snippet")" ]; then
        echo "= $CFG already has these overlays"
        exit 0
    fi
    backup "$CFG"
    echo "+ write the lcdtop button block into $CFG"
    if [ "$DRY" -eq 1 ]; then
        sed 's/^/    /' "$HERE/config.txt.snippet"
    else
        TMP=$(mktemp)
        # The command substitution drops trailing newlines, so repeated runs
        # do not pile up blank lines at the end of the file.
        {
            printf '%s\n\n' "$(sed "$STRIP" "$CFG")"
            cat "$HERE/config.txt.snippet"
        } > "$TMP"
        # Write through the existing file: the boot partition is FAT and the
        # firmware wants this exact path, so do not replace the inode.
        cat "$TMP" > "$CFG"
        rm -f "$TMP"
    fi
    echo "Reboot for the new buttons:  sudo systemctl reboot"
    exit 0
fi

echo "## 1. restart wrapper"
put "$HERE/lcdtop-run" "$HOME/.local/bin/lcdtop-run" 755

echo "## 1b. release updater"
put "$HERE/update.sh" "$HOME/.local/bin/lcdtop-update" 755

echo "## 1c. lcdctl (drive the panel from a shell)"
put "$HERE/lcdctl" "$HOME/lcdctl" 755

echo "## 2. ~/.screenrc for the lcd session"
put "$HERE/screenrc" "$HOME/.screenrc" 644

echo "## 3. ~/.lcdtop.toml (only if absent)"
if [ -e "$HOME/.lcdtop.toml" ]; then
    echo "= $HOME/.lcdtop.toml exists, left alone"
else
    run install -D -m 644 "$HERE/lcdtop.toml" "$HOME/.lcdtop.toml"
fi

echo "## done"
[ -x "$HOME/.local/bin/lcdtop" ] || echo "NOTE: ~/.local/bin/lcdtop is missing: run 'make deploy' from the Mac or ~/.local/bin/lcdtop-update here"
cat <<MSG
Recreate the lcd session so the new ~/.screenrc takes effect (the service
restarts it within 2 s):   screen -S lcd -X quit
Buttons other than KEY1 need the overlays:   sudo ./install.sh --system
MSG
exit 0
