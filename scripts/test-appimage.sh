#!/usr/bin/env bash
# Starts the client's AppImage on a screen that isn't there (Xvfb), plays a little with
# the keyboard alone, and keeps screenshots in dist/screens. Fails if it shows nothing, or
# if the keys don't get a lamp taken.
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
# Nothing manages windows here, so nothing gives them the keyboard.
xdotool search --onlyvisible --name Talecraft windowfocus --sync
keys() { xdotool key --delay 150 "$@"; sleep 1; }
keys Down Down
shot chosen
xdotool type --delay 80 "lamp"
sleep 1
shot found
keys Return
sleep 3
keys Tab Right
shot actions
xdotool type --delay 80 "/ta"
sleep 1
shot suggestions
keys Escape Escape
xdotool type --delay 80 "/take lamp"
sleep 1
keys Return
keys ctrl+k
shot palette
keys Escape
shot game
save="$home/talecraft/saves/lamp-and-key/autosave.json"
grep -q "Taken: brass lamp" "$save" || { echo "error: the keys didn't take the lamp" >&2; exit 1; }
echo "played with the keyboard alone"
