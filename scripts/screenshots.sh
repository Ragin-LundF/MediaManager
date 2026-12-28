#!/bin/bash
# Takes screenshots of MediaManager in demo mode: invented titles, painted posters, no access to your data.
#
# Usage:  scripts/screenshots.sh [name=link ...]
#   Without arguments: the scenes below. Output: target/screenshots/<name>.png (window only, no shadow).
#   A link picks page and look, see crates/mediamanager/src/app/demo/link.rs, for example
#   scripts/screenshots.sh 'mine=lib/movies?theme=vorspann&mode=dark&layout=shelf&width=1000&height=700'
#
# Needs macOS with Xcode command line tools and Screen Recording permission for the app that runs this script.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$root"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH" # rustup proxy, so rust-toolchain.toml applies

SCENES=(
  "01-posters-depot-light=lib/movies"
  "02-shelf-videothek-dark=lib/movies?theme=videothek&mode=dark&layout=shelf"
  "03-gaps-vorspann-dark-small=lib/movies?theme=vorspann&mode=dark&gap=fanart&width=1000&height=700"
  "04-posters-lichtspiel-dark-de=lib/movies?theme=lichtspiel&mode=dark&lang=de"
  "05-table-testbild-light=lib/series?theme=testbild&layout=table"
  "06-palette-depot-dark=lib/movies?mode=dark&open=palette"
  "07-activity-lichtspiel-light=lib/series?theme=lichtspiel&open=activity"
  "08-settings-vorspann-light=lib/movies?theme=vorspann&open=settings"
  "09-shelf-depot-light=lib/series?layout=shelf"
  "10-first-run-videothek-light=welcome?theme=videothek"
)
[ $# -gt 0 ] && SCENES=("$@")

out="$root/target/screenshots"
tool="$out/screenshot-tool"
app_pid=""

quit_app() {
  if [ -n "$app_pid" ]; then
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
  fi
  app_pid=""
}
trap quit_app EXIT

mkdir -p "$out"
cargo build -p mediamanager --release
[ "$tool" -nt scripts/screenshot-tool.swift ] || swiftc -O -o "$tool" scripts/screenshot-tool.swift

for scene in "${SCENES[@]}"; do
  name="${scene%%=*}"
  link="${scene#*=}"
  case "$link" in *\?*) link="$link&draw=1" ;; *) link="$link?draw=1" ;; esac
  MEDIAMANAGER_DEMO="$link" "$root/target/release/MediaManager" &
  app_pid=$!
  sleep "${SETTLE:-4}"
  window="$("$tool" "$app_pid")" || { echo "screenshots: no window for $name" >&2; exit 1; }
  screencapture -x -o -l"$window" "$out/$name.png"
  quit_app
  echo "target/screenshots/$name.png"
done
