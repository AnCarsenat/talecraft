#!/usr/bin/env bash
# Builds the Godot client as an AppImage: dist/Talecraft-<version>-x86_64.AppImage
#
#   scripts/build-appimage.sh                       build (needs appimagetool)
#   scripts/build-appimage.sh --fetch-appimagetool  download appimagetool into target/tools first
#   scripts/build-appimage.sh --appdir-only         stop after build/appimage/AppDir (no appimagetool)
#
# Needs: Rust, Godot 4.7+ (GODOT=/path/to/godot to choose one) with its export templates.
# When run, the AppImage adds itself to the start menu (see packaging/appimage/AppRun).
set -euo pipefail
cd "$(dirname "$0")/.."

fetch=0
appdir_only=0
for arg in "$@"; do
  case "$arg" in
    --fetch-appimagetool) fetch=1 ;;
    --appdir-only) appdir_only=1 ;;
    *) echo "usage: $0 [--fetch-appimagetool] [--appdir-only]" >&2; exit 2 ;;
  esac
done

GODOT=${GODOT:-godot}
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
appdir=build/appimage/AppDir
output="dist/Talecraft-$version-x86_64.AppImage"

step() { printf '\n\e[1m== %s\e[0m\n' "$*"; }
die() { echo "error: $*" >&2; exit 1; }

command -v "$GODOT" >/dev/null || die "Godot not found (set GODOT=/path/to/godot)"

appimagetool=""
if (( ! appdir_only )); then
  if [[ -n "${APPIMAGETOOL:-}" ]]; then appimagetool=$APPIMAGETOOL
  elif command -v appimagetool >/dev/null; then appimagetool=$(command -v appimagetool)
  elif [[ -x target/tools/appimagetool-x86_64.AppImage ]]; then appimagetool=target/tools/appimagetool-x86_64.AppImage
  elif (( fetch )); then
    step "Downloading appimagetool"
    mkdir -p target/tools
    curl -sSfL -o target/tools/appimagetool-x86_64.AppImage "$APPIMAGETOOL_URL"
    chmod +x target/tools/appimagetool-x86_64.AppImage
    appimagetool=target/tools/appimagetool-x86_64.AppImage
  else
    die "appimagetool not found: install it, set APPIMAGETOOL, or rerun with --fetch-appimagetool"
  fi
fi

step "Building the Rust extension (release)"
cargo build --release --locked -p talecraft-godot
mkdir -p godot/bin godot/.godot
cp target/release/libtalecraft_godot.so godot/bin/
echo "res://talecraft.gdextension" > godot/.godot/extension_list.cfg

step "Exporting the Godot project"
rm -rf build/godot && mkdir -p build/godot
marker=$(mktemp)
rc=0
"$GODOT" --headless --path godot --export-release "Linux" ../build/godot/talecraft.x86_64 \
  > build/godot-export.log 2>&1 || rc=$?
if (( rc != 0 )); then
  if [[ -f build/godot/talecraft.x86_64 && build/godot/talecraft.x86_64 -nt "$marker" ]]; then
    # Some Godot editor builds abort at shutdown, after the export is written, when a
    # GDExtension is loaded. The export is verified by the smoke test below instead.
    echo "warning: the Godot editor exited with code $rc after writing the export;" >&2
    echo "         verifying the exported game by running it (see build/godot-export.log)" >&2
  else
    tail -n 30 build/godot-export.log >&2
    die "Godot export failed (exit $rc)"
  fi
fi
rm -f "$marker"

step "Smoke test: the exported game starts and loads the Rust core"
timeout 60 build/godot/talecraft.x86_64 --headless --quit-after 10 > build/smoke.log 2>&1 \
  || { cat build/smoke.log >&2; die "the exported game did not run"; }
grep -q "Initialize godot-rust" build/smoke.log \
  || { cat build/smoke.log >&2; die "the exported game did not load the Rust extension"; }
echo "ok"

step "Assembling $appdir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/lib/talecraft" \
  "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/scalable/apps"
cp build/godot/talecraft.x86_64 build/godot/libtalecraft_godot.so "$appdir/usr/lib/talecraft/"
cp packaging/appimage/AppRun "$appdir/AppRun"
cp packaging/appimage/talecraft.desktop "$appdir/talecraft.desktop"
cp packaging/appimage/talecraft.desktop "$appdir/usr/share/applications/talecraft.desktop"
cp godot/icon.svg "$appdir/talecraft.svg"
cp godot/icon.svg "$appdir/usr/share/icons/hicolor/scalable/apps/talecraft.svg"
ln -s talecraft.svg "$appdir/.DirIcon"
chmod +x "$appdir/AppRun"
echo "ok"

if (( appdir_only )); then
  echo; echo "AppDir ready: $appdir (run $appdir/AppRun to try it)"
  exit 0
fi

step "Packing $output"
mkdir -p dist
rm -f "$output"
ARCH=x86_64 VERSION="$version" APPIMAGE_EXTRACT_AND_RUN=1 "$appimagetool" --no-appstream "$appdir" "$output"

step "Smoke test: the AppImage runs"
TALECRAFT_NO_INTEGRATION=1 APPIMAGE_EXTRACT_AND_RUN=1 timeout 60 "$output" --headless --quit-after 10 \
  > build/smoke-appimage.log 2>&1 || { cat build/smoke-appimage.log >&2; die "the AppImage did not run"; }
echo "ok"

echo; echo "Built $output"
