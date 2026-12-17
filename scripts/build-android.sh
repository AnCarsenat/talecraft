#!/usr/bin/env bash
# Builds the Godot client for Android: dist/Talecraft-<version>-<abi>.apk
#
#   scripts/build-android.sh            for phones (arm64)
#   scripts/build-android.sh x86_64     for an emulator on a PC
#
# Needs: Rust with the Android target (rustup target add aarch64-linux-android), Godot 4.7+
# with its export templates, Java 17+, and the Android SDK (ANDROID_HOME) with an NDK
# (ANDROID_NDK_HOME).
#
# Signing: set GODOT_ANDROID_KEYSTORE_DEBUG_PATH, _USER and _PASSWORD to use your key.
# Without, each build gets a key of its own, and Android only installs it over another one
# after that is uninstalled.
set -euo pipefail
cd "$(dirname "$0")/.."

GODOT=${GODOT:-godot}
API=24
abi=${1:-arm64}
case "$abi" in
  arm64)  target=aarch64-linux-android; preset="Android" ;;
  x86_64) target=x86_64-linux-android;  preset="Android emulator" ;;
  *) echo "usage: $0 [arm64|x86_64]" >&2; exit 2 ;;
esac

step() { printf '\n\e[1m== %s\e[0m\n' "$*"; }
die() { echo "error: $*" >&2; exit 1; }

command -v "$GODOT" >/dev/null || die "Godot not found (set GODOT=/path/to/godot)"
command -v keytool >/dev/null || die "Java not found (keytool)"
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
[[ -d "$sdk" ]] || die "Android SDK not found (set ANDROID_HOME)"
ndk=${ANDROID_NDK_HOME:-$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -n 1)}
[[ -d "$ndk" ]] || die "Android NDK not found (set ANDROID_NDK_HOME)"
tools=$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)
[[ -d "$tools" ]] || die "no compiler in the NDK at $ndk"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
output="dist/Talecraft-$version-$abi.apk"

step "Building the Rust extension for this computer (Godot loads it to export)"
cargo build --locked -p talecraft-godot
mkdir -p godot/bin
cp "${CARGO_TARGET_DIR:-target}/debug/libtalecraft_godot.so" godot/bin/

step "Building the Rust extension for $target"
name=${target//-/_}
export "CC_$name=$tools/$target$API-clang" "CXX_$name=$tools/$target$API-clang++" "AR_$name=$tools/llvm-ar"
export "CARGO_TARGET_$(echo "$name" | tr '[:lower:]' '[:upper:]')_LINKER=$tools/$target$API-clang"
export ANDROID_NDK_ROOT="$ndk" ANDROID_NDK="$ndk"
# Phones with 16 KiB pages refuse libraries aligned for smaller ones.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
cargo build --release --locked -p talecraft-godot --target "$target"
mkdir -p "godot/bin/android/$abi" godot/.godot
"$tools/llvm-strip" -o "godot/bin/android/$abi/libtalecraft_godot.so" "target/$target/release/libtalecraft_godot.so"
echo "res://talecraft.gdextension" > godot/.godot/extension_list.cfg

if [[ -z "${GODOT_ANDROID_KEYSTORE_DEBUG_PATH:-}" ]]; then
  step "Making a key to sign with"
  export GODOT_ANDROID_KEYSTORE_DEBUG_PATH="$PWD/build/android.keystore"
  export GODOT_ANDROID_KEYSTORE_DEBUG_USER=talecraft GODOT_ANDROID_KEYSTORE_DEBUG_PASSWORD=talecraft
  mkdir -p build
  [[ -f "$GODOT_ANDROID_KEYSTORE_DEBUG_PATH" ]] || keytool -genkeypair -noprompt \
    -keystore "$GODOT_ANDROID_KEYSTORE_DEBUG_PATH" -storepass talecraft -keypass talecraft \
    -alias talecraft -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Talecraft" 2>/dev/null
fi

step "Exporting the Godot project"
# Godot reads the SDK's place from its editor settings: settings of our own, so yours stay.
config=$(mktemp -d)
trap 'rm -rf "$config"' EXIT
mkdir -p "$config/godot"
java_home=${JAVA_HOME:-$(dirname "$(dirname "$(readlink -f "$(command -v keytool)")")")}
minor=$("$GODOT" --version | cut -d. -f1,2)
cat > "$config/godot/editor_settings-$minor.tres" <<SETTINGS
[gd_resource type="EditorSettings" format=3]

[resource]
export/android/android_sdk_path = "$sdk"
export/android/java_sdk_path = "$java_home"
SETTINGS
mkdir -p build/godot dist
rm -f build/godot/talecraft.apk
XDG_CONFIG_HOME="$config" "$GODOT" --headless --path godot --import || true
XDG_CONFIG_HOME="$config" "$GODOT" --headless --path godot --export-debug "$preset" ../build/godot/talecraft.apk
[[ -s build/godot/talecraft.apk ]] || die "Godot exported no APK"
mv build/godot/talecraft.apk "$output"
echo
echo "Built $output ($(du -h "$output" | cut -f1))"
