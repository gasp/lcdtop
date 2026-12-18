#!/bin/sh
# Set up lcdtop for the current user (pi) on the Pi. No root needed:
#   ./install.sh [--dry-run]
# Everything goes into $HOME; changed files are backed up as <file>.bak-<timestamp>.
#
# The system changes are separate and need root:
#   sudo ./install.sh --system [--dry-run]
# - the gpio-key overlays for the joystick and KEY3 in /boot/firmware/config.txt
# - a polkit rule letting pi power off, reboot, switch the network and start /
#   stop ssh and the web server without sudo (/etc/polkit-1/rules.d/50-lcdtop.rules)
# - a udev rule letting the video group switch the backlight
#   (/etc/udev/rules.d/90-lcdtop-backlight.rules)
# Every step is idempotent: an unchanged file is left alone.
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
    echo "## S1. gpio-key overlays in $CFG (root)"
    # The block is delimited by markers so it can be replaced, not just added:
    # the keycodes change when the panel is remounted. The first version
    # shipped without markers, so that one is matched by its comment header
    # and its last overlay line instead.
    STRIP="/^# >>> lcdtop buttons >>>$/,/^# <<< lcdtop buttons <<<$/d
/^# lcdtop: expose every button/,/label=lcdpress$/d"
    if [ "$(sed -n '/^# >>> lcdtop buttons >>>$/,/^# <<< lcdtop buttons <<<$/p' "$CFG")" \
       = "$(cat "$HERE/config.txt.snippet")" ]; then
        echo "= $CFG already has these overlays"
    else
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
    fi

    USR="${SUDO_USER:-pi}"
    # Checks run as pi, not root: root is always allowed.
    as_user() { sudo -u "$USR" sh -c "$1" >/dev/null 2>&1; }

    RULE=/etc/polkit-1/rules.d/50-lcdtop.rules
    echo "## S2. polkit rule: pi may power off, reboot, switch the network, start/stop ssh + http"
    # polkit only loads *.rules, so the .bak-<timestamp> copy put() leaves
    # next to it is inert. polkitd watches the directory: no restart needed.
    [ -e /etc/polkit-1/rules.d/50-lcdtop-power.rules ] \
        && run rm -f /etc/polkit-1/rules.d/50-lcdtop-power.rules
    put "$HERE/lcdtop.rules" "$RULE" 644

    UDEV=/etc/udev/rules.d/90-lcdtop-backlight.rules
    BL=/sys/class/backlight/backlight_gpio/bl_power
    echo "## S3. udev rule: the video group may switch the backlight"
    put "$HERE/90-lcdtop-backlight.rules" "$UDEV" 644
    # Apply it to the device that already exists; at boot udev does it.
    run udevadm control --reload
    run udevadm trigger --action=change --subsystem-match=backlight

    if [ "$DRY" -eq 0 ]; then
        echo "## check (as $USR)"
        # pkcheck exits 0 only when the action is granted without asking; give
        # polkitd and udev a moment to notice the freshly written rules.
        sleep 1
        for a in org.freedesktop.login1.power-off org.freedesktop.NetworkManager.network-control; do
            if as_user "pkcheck --action-id $a --process \$\$"; then
                echo "= $a granted"
            else
                echo "WARNING: $a not granted yet: check $RULE and 'journalctl -u polkit'" >&2
            fi
        done
        # polkit takes --detail only from privileged callers, so this one runs
        # as root, asking about a process of pi's.
        a=org.freedesktop.systemd1.manage-units
        if pkcheck --action-id $a --process "$(pgrep -u "$USR" -o)" \
               --detail unit ssh.service --detail verb stop >/dev/null 2>&1; then
            echo "= $a (ssh.service stop) granted"
        else
            echo "WARNING: $a (ssh.service stop) not granted yet: check $RULE" >&2
        fi
        if as_user "test -w $BL"; then
            echo "= $BL writable"
        else
            echo "WARNING: $BL not writable by $USR: check $UDEV" >&2
        fi
        echo "## after a reboot"
        sh "$HERE/boot-check.sh" \
            || echo "WARNING: a reboot would leave something off: see the NO lines" >&2
    fi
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
Buttons other than KEY1 need the overlays, and the sys screen's actions the
polkit and udev rules (all root):   sudo ./install.sh --system
MSG
exit 0
