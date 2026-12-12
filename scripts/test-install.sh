#!/usr/bin/env bash
# Tests for install.sh against a fake local release (no network). Run by the gauntlet
# (stage 4) on Linux x86_64; other systems skip it.
set -euo pipefail
cd "$(dirname "$0")/.."

[[ "$(uname -s)-$(uname -m)" == "Linux-x86_64" ]] || { echo "  n/a   install.sh test (Linux x86_64 only)"; exit 0; }

work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail() { echo "  FAIL  $*" >&2; exit 1; }
ok() { echo "  ok    $*"; }

name=talecraft-nightly-x86_64-unknown-linux-gnu
release="$work/release"; mkdir -p "$release/$name"
printf '#!/bin/sh\necho talecraft-stub "$@"\n' > "$release/$name/talecraft"
chmod +x "$release/$name/talecraft"
tar -czf "$release/$name.tar.gz" -C "$release" "$name"
rm -r "${release:?}/$name"
(cd "$release" && sha256sum -- * > SHA256SUMS.txt)

for shell in sh dash bash; do
  command -v "$shell" >/dev/null || continue
  dir="$work/$shell/bin"
  out=$(TALECRAFT_RELEASE_URL="file://$release" TALECRAFT_INSTALL_DIR="$dir" PATH="/usr/bin:/bin" "$shell" install.sh 2>&1) ||
    fail "[$shell] install failed: $out"
  [[ "$("$dir/talecraft" hi)" == "talecraft-stub hi" ]] || fail "[$shell] installed binary doesn't run"
  [[ "$out" == *"is not on your PATH"* ]] || fail "[$shell] no PATH hint: $out"
  ok "[$shell] installs the binary and says how to add it to PATH"
  out=$(TALECRAFT_RELEASE_URL="file://$release" TALECRAFT_INSTALL_DIR="$dir" PATH="$dir:/usr/bin:/bin" "$shell" install.sh 2>&1) ||
    fail "[$shell] reinstall failed: $out"
  [[ "$out" == *"Run: talecraft"* ]] || fail "[$shell] reinstall with dir on PATH: $out"
  ok "[$shell] reinstalls over itself; no PATH hint when it's on PATH"
done

# A tampered archive is refused and nothing is installed.
cp -r "$release" "$work/bad"
printf 'junk' >> "$work/bad/$name.tar.gz"
if out=$(TALECRAFT_RELEASE_URL="file://$work/bad" TALECRAFT_INSTALL_DIR="$work/bad-bin" sh install.sh 2>&1); then
  fail "a tampered archive was installed"
fi
[[ "$out" == *"checksum mismatch"* ]] || fail "tampered: wrong message: $out"
[[ ! -e "$work/bad-bin/talecraft" ]] || fail "tampered: something was installed"
ok "a tampered download is refused and nothing is installed"

# A missing release is a clear error.
if out=$(TALECRAFT_RELEASE_URL="file://$work/nowhere" TALECRAFT_INSTALL_DIR="$work/x" sh install.sh 2>&1); then
  fail "a missing release succeeded"
fi
[[ "$out" == *"download failed"* ]] || fail "missing release: $out"
ok "a missing release says the download failed"
