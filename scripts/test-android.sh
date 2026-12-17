#!/usr/bin/env bash
# Starts the client on the connected Android device or emulator, plays a little by tapping,
# and keeps screenshots in dist/screens. Fails if it stops or shows nothing.
# Needs: adb, imagemagick.
#
#   scripts/test-android.sh dist/Talecraft-0.0.1-x86_64.apk
set -euo pipefail
cd "$(dirname "$0")/.."

app=io.github.ancarsenat.talecraft
mkdir -p dist/screens
shot() {
  adb exec-out screencap -p > "dist/screens/$1.png"
  # A screen with text has many colours; an empty one only a few.
  local colours
  colours=$(identify -format %k "dist/screens/$1.png")
  echo "$1: $colours colours"
  (( colours > 300 )) && return
  echo "error: $1 is as good as empty; see dist/screens/android-log.txt" >&2
  exit 1
}
alive() {
  adb shell pidof "$app" >/dev/null && return
  echo "error: the app is gone ($1). Its last words:" >&2
  adb logcat -d | grep -iE "godot|talecraft|rust|DEBUG  *:|AndroidRuntime" | tail -n 60 >&2
  exit 1
}

adb install -r "$1"
adb logcat -c
adb shell monkey -p "$app" -c android.intent.category.LAUNCHER 1 >/dev/null
sleep 25
adb logcat -d | grep -iE "godot|talecraft|DEBUG|libc  " > dist/screens/android-log.txt || true
alive "after starting"
if grep -E "SCRIPT ERROR|panicked" dist/screens/android-log.txt; then
  echo "error: see above" >&2
  exit 1
fi
shot menu

size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -n 1)
w=${size%x*} h=${size#*x}
# Scrolls down to the stories and opens the one in the middle of the screen.
adb shell input swipe $((w / 2)) $((h * 8 / 10)) $((w / 2)) $((h * 4 / 10)) 600
sleep 3
shot stories
adb shell input tap $((w / 2)) $((h / 2))
sleep 8
alive "after opening a story"
shot game
adb shell input keyevent KEYCODE_BACK
sleep 4
shot back
alive "after going back"
echo "ok: started, played and went back; screenshots in dist/screens"
