#!/bin/sh
# Dump every screen, and the sys dialogs, as text and as an HTML gallery.
#   tools/shots.sh OUTDIR [lcdtop command...]
# The command defaults to the local debug build (fake data on a Mac); give
# `ssh pi@pibox .local/bin/lcdtop` to dump the Pi's real screens instead
# (`make shots` / `make shots-pi`).
#
# Keys are the ssh bindings: j/k move, r is the joystick press, l flips the
# answer. No state here ever presses r on "yes", so nothing is carried out.
set -eu

OUT=${1:?usage: tools/shots.sh OUTDIR [lcdtop command...]}
shift
[ $# -gt 0 ] || set -- target/debug/lcdtop
mkdir -p "$OUT"

# name | screen | keys | caption
STATES='1-info|1||info: health and the key log
2-net|2||net: interfaces, gateway, DNS
3-usage|3||usage: CPU, memory, disk, processes
4-sys|4||sys: the system block, then the actions
5-sys-cursor|4|jj|sys: cursor on ssh
6-sys-stop-ssh|4|jjr|sys: stop ssh? (starts on no)
7-sys-stop-ssh-yes|4|jjrl|sys: stop ssh?, joystick moved to yes (not pressed)
8-sys-screen-off|4|r|sys: screen off? (no red band: undone by any button)
9-sys-power-off|4|jjjjr|sys: power off?
10-sys-network-off|4|jr|sys: network off? (red: ssh drops)'

html="$OUT/index.html"
cat > "$html" <<'EOF'
<!doctype html>
<meta charset="utf-8">
<title>lcdtop screens</title>
<style>
  body { background: #1b1b1b; color: #ccc; font: 14px system-ui, sans-serif; margin: 24px; }
  h1 { font-size: 18px; font-weight: 600; }
  .grid { display: flex; flex-wrap: wrap; gap: 24px; }
  figure { margin: 0; }
  figcaption { margin-top: 6px; max-width: 32ch; font-size: 12px; color: #999; }
  /* 32x21 cells, roughly the panel's 4x6 font aspect */
  pre.lcd { margin: 0; padding: 6px; background: #000; border: 1px solid #444;
            font: 13px/1.0 ui-monospace, Menlo, monospace; letter-spacing: 0; }
  pre.lcd span { white-space: pre; }
</style>
<h1>lcdtop screens</h1>
<div class="grid">
EOF

printf '%s\n' "$STATES" | while IFS='|' read -r name screen keys caption; do
    # Only when there are keys: through ssh an empty argument would vanish
    # and --keys would swallow the next option.
    k=${keys:+--keys $keys}
    "$@" --once --screen "$screen" $k > "$OUT/$name.txt"
    {
        echo "<figure>"
        "$@" --once --html --screen "$screen" $k
        echo "<figcaption>$name: $caption</figcaption></figure>"
    } >> "$html"
    echo "$OUT/$name.txt"
done
echo "</div>" >> "$html"
echo "$html"
