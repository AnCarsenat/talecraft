#!/usr/bin/env bash
# Starts the client's AppImage on a screen that isn't there (Xvfb), plays a little by
# clicking, and keeps screenshots in dist/screens. Fails if it shows nothing.
#
#   scripts/test-appimage.sh dist/Talecraft-0.0.1-x86_64.AppImage
#
# Needs: xvfb, xdotool, imagemagick.
set -euo pipefail
cd "$(dirname "$0")/.."

app=$(realpath "$1")
mkdir -p dist/screens
home=$(mktemp -d)
export DISPLAY=:93 TALECRAFT_NO_INTEGRATION=1 TALECRAFT_KEYRING=off XDG_DATA_HOME="$home"
Xvfb $DISPLAY -screen 0 1280x800x24 &
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$home"' EXIT
sleep 2
"$app" --appimage-extract-and-run --resolution 1280x800 --position 0,0 -- --folder="$home/talecraft" \
  > dist/screens/desktop-log.txt 2>&1 &
shot() {
  import -window root "dist/screens/desktop-$1.png"
  # A screen with text and cards has many colours; an empty one only a few.
  local colours
  colours=$(identify -format %k "dist/screens/desktop-$1.png")
  echo "desktop-$1: $colours colours"
  (( colours > ${2:-300} )) || { echo "error: desktop-$1 is as good as empty" >&2; cat dist/screens/desktop-log.txt >&2; exit 1; }
}
sleep 15
shot menu
xdotool mousemove 640 600 click 5 click 5 click 5
sleep 1
shot stories
