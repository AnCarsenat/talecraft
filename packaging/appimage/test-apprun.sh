#!/usr/bin/env bash
# Tests for AppRun's start menu integration, using a stub game binary (no Godot needed).
# Run by the gauntlet (stage 4). Exits 1 on the first failure.
set -euo pipefail
cd "$(dirname "$0")"

need() { command -v "$1" >/dev/null || { echo "missing tool: $1 ($2)" >&2; exit 1; }; }
need desktop-file-validate "package desktop-file-utils"

work=$(mktemp -d); trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
appdir="$work/AppDir"
mkdir -p "$appdir/usr/lib/talecraft"
cp AppRun "$appdir/AppRun"
cp ../../godot/icon.svg "$appdir/talecraft.svg"
cat > "$appdir/usr/lib/talecraft/talecraft.x86_64" <<'STUB'
#!/bin/sh
printf '%s\n' "$@" > "$STUB_ARGS"
STUB
chmod +x "$appdir/usr/lib/talecraft/talecraft.x86_64"

fail() { echo "  FAIL  $*" >&2; exit 1; }
# desktop-file-validate exits 0 on warnings; treat any output as a failure.
validate() { local out; out=$(desktop-file-validate "$1" 2>&1) && [[ -z "$out" ]] || { echo "$out" >&2; return 1; }; }
ok() { echo "  ok    $*"; }

run() { # run <home> [env...] -- [args...]
    local home=$1; shift
    local envs=(); while [[ $# -gt 0 && $1 != -- ]]; do envs+=("$1"); shift; done; shift
    env -i PATH="$PATH" HOME="$home" STUB_ARGS="$work/args" "${envs[@]}" "$appdir/AppRun" "$@"
}

echo "AppRun tests"

home="$work/home1"; mkdir -p "$home"
run "$home" APPIMAGE=/opt/apps/Talecraft.AppImage -- --verbose "two words"
desktop="$home/.local/share/applications/talecraft.desktop"
icon="$home/.local/share/icons/hicolor/scalable/apps/talecraft.svg"
[[ $(cat "$work/args") == $'--verbose\ntwo words' ]] || fail "arguments reach the game unchanged"
ok "arguments reach the game unchanged"
[[ -f "$desktop" && -f "$icon" ]] || fail "first run creates the menu entry and icon"
ok "first run creates the menu entry and icon"
grep -qxF 'Exec="/opt/apps/Talecraft.AppImage"' "$desktop" || fail "Exec points at the AppImage"
ok "Exec points at the AppImage"
validate "$desktop" || fail "the entry is a valid desktop file"
ok "the entry is a valid desktop file"

before=$(stat -c %Y "$desktop"); sleep 1
run "$home" APPIMAGE=/opt/apps/Talecraft.AppImage --
[[ $(stat -c %Y "$desktop") == "$before" ]] || fail "a second run from the same place rewrites nothing"
ok "a second run from the same place rewrites nothing"

moved='/home/me/My Games/$weird "name".AppImage'
run "$home" APPIMAGE="$moved" --
grep -qxF 'Exec="/home/me/My Games/\\$weird \\"name\\".AppImage"' "$desktop" || {
    grep '^Exec=' "$desktop" >&2; fail "moving the AppImage updates Exec, quoted and escaped"; }
ok "moving the AppImage updates Exec, quoted and escaped"
validate "$desktop" || fail "the escaped entry is still valid"
ok "the escaped entry is still valid"

rm -f "$work/args"
run "$home" APPIMAGE=/opt/apps/Talecraft.AppImage -- --remove-desktop-integration > /dev/null
[[ ! -e "$desktop" && ! -e "$icon" ]] || fail "--remove-desktop-integration removes the entry and icon"
ok "--remove-desktop-integration removes the entry and icon"
[[ ! -e "$work/args" ]] || fail "--remove-desktop-integration does not start the game"
ok "--remove-desktop-integration does not start the game"

home="$work/home2"; mkdir -p "$home"
run "$home" APPIMAGE=/opt/apps/Talecraft.AppImage TALECRAFT_NO_INTEGRATION=1 --
[[ ! -e "$home/.local" ]] || fail "TALECRAFT_NO_INTEGRATION=1 writes nothing"
ok "TALECRAFT_NO_INTEGRATION=1 writes nothing"

home="$work/home3"; mkdir -p "$home"
run "$home" --
[[ ! -e "$home/.local" ]] || fail "outside an AppImage (no APPIMAGE), nothing is written"
ok "outside an AppImage (no APPIMAGE), nothing is written"

home="$work/home4"; mkdir -p "$home/.local"; chmod 555 "$home/.local"
rm -f "$work/args"
run "$home" APPIMAGE=/opt/apps/Talecraft.AppImage -- 2> "$work/err"
[[ -f "$work/args" ]] || fail "the game still starts when the menu entry cannot be written"
grep -q "could not add the start menu entry" "$work/err" || fail "a read-only home gives a warning"
ok "a read-only home: warning, and the game still starts"

echo "all AppRun tests passed"
