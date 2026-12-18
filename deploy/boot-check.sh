#!/bin/sh
# Will a reboot bring back everything the sys screen can switch off? Read-only,
# needs no root:
#   sh boot-check.sh          (on the Pi; `make check-perms` runs it over ssh)
# lcdtop itself never makes a change that outlives a boot: units are only
# started or stopped, network devices only disconnected, and the app switches
# the backlight on when it starts. What comes back is what is enabled, which
# this checks. Exit status 1 when something would stay off.
ok=0
pass() { echo "yes  $1"; }
fail() { echo "NO   $1  (fix: $2)"; ok=1; }

enabled() {
    for u in "$@"; do
        systemctl -q is-enabled "$u" 2>/dev/null && return 0
    done
    return 1
}

# Each unit counts as starting at boot when its service or its socket is enabled.
if enabled ssh.service ssh.socket; then
    pass "ssh starts at boot"
else
    fail "ssh starts at boot" "sudo systemctl enable ssh"
fi

# The web server lcdtop switches: the first of these installed, as in
# HTTP_UNITS in src/screens/system.rs.
http=""
for u in nginx apache2 lighttpd caddy httpd; do
    if systemctl cat "$u.service" >/dev/null 2>&1; then http=$u; break; fi
done
if [ -z "$http" ]; then
    echo "-    no web server installed"
elif enabled "$http.service" "$http.socket"; then
    pass "http ($http) starts at boot"
else
    fail "http ($http) starts at boot" "sudo systemctl enable $http"
fi

if enabled NetworkManager.service; then
    pass "NetworkManager starts at boot"
else
    fail "NetworkManager starts at boot" "sudo systemctl enable NetworkManager"
fi
# `nmcli networking off` is saved in /var/lib and survives a reboot. lcdtop
# never uses it, but someone else may have.
if [ "$(nmcli networking 2>/dev/null)" = disabled ]; then
    fail "networking enabled" "nmcli networking on"
else
    pass "networking enabled"
fi

exit $ok
