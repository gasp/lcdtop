#!/bin/sh
# Fetch the latest lcdtop release from GitHub into ~/.local/bin and restart
# the running app (SIGTERM: the wrapper respawns it at once). Runs on the Pi:
#   update.sh            latest release
#   update.sh v0.2.0     a specific tag
# Set GITHUB_TOKEN for a private repository.
set -eu

REPO="${LCDTOP_REPO:-gasp/lcdtop}"
TARGET="${LCDTOP_TARGET:-armv7-unknown-linux-musleabihf}"
ASSET="lcdtop-$TARGET"
BIN="$HOME/.local/bin/lcdtop"
TAG="${1:-latest}"

if [ "$TAG" = "latest" ]; then
    BASE="https://github.com/$REPO/releases/latest/download"
else
    BASE="https://github.com/$REPO/releases/download/$TAG"
fi
AUTH=""
[ -n "${GITHUB_TOKEN:-}" ] && AUTH="Authorization: token $GITHUB_TOKEN"

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
cd "$TMP"
echo "fetching $BASE/$ASSET"
curl -fsSL ${AUTH:+-H "$AUTH"} -o "$ASSET" "$BASE/$ASSET"
curl -fsSL ${AUTH:+-H "$AUTH"} -o "$ASSET.sha256" "$BASE/$ASSET.sha256"
sha256sum -c "$ASSET.sha256"

mkdir -p "$(dirname "$BIN")"
if [ -x "$BIN" ] && cmp -s "$ASSET" "$BIN"; then
    echo "already up to date: $("$BIN" --version)"
    exit 0
fi
install -m 755 "$ASSET" "$BIN.new"
mv "$BIN.new" "$BIN"
echo "installed $("$BIN" --version)"
if pkill -TERM -x lcdtop 2>/dev/null; then
    echo "restarted the running instance"
fi
