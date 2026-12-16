#!/bin/sh
# Installs the `talecraft` command: the latest nightly build for your system, checked
# against the release's SHA256SUMS.txt, into ~/.local/bin (or $TALECRAFT_INSTALL_DIR).
#
#   curl -sSfL https://raw.githubusercontent.com/AnCarsenat/talecraft/main/install.sh | sh
#
# No prebuilt binary for your system? It builds from source with cargo instead.
# Uninstall: talecraft menu --remove; rm ~/.local/bin/talecraft (your saves and config stay in ~/.local/share
# and ~/.config/talecraft).
set -eu

repo="AnCarsenat/talecraft"
base="${TALECRAFT_RELEASE_URL:-https://github.com/$repo/releases/download/nightly}"
dir="${TALECRAFT_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target=x86_64-unknown-linux-gnu ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  *) target= ;;
esac

from_source() {
  command -v cargo >/dev/null 2>&1 ||
    die "no prebuilt talecraft for $(uname -s) $(uname -m), and cargo is not installed (get Rust from https://rustup.rs, then run this again)"
  say "No prebuilt binary for $(uname -s) $(uname -m): building from source with cargo (a few minutes)."
  cargo install --locked --git "https://github.com/$repo" talecraft-cli --root "$(dirname "$dir")"
}

if [ -z "$target" ]; then
  from_source
else
  command -v curl >/dev/null 2>&1 || die "curl is needed"
  command -v tar >/dev/null 2>&1 || die "tar is needed"
  if command -v sha256sum >/dev/null 2>&1; then sum() { sha256sum "$1"; }
  elif command -v shasum >/dev/null 2>&1; then sum() { shasum -a 256 "$1"; }
  else die "sha256sum or shasum is needed to check the download"; fi

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  name="talecraft-nightly-$target"
  say "Downloading $name..."
  curl -sSfL -o "$tmp/$name.tar.gz" "$base/$name.tar.gz" || die "download failed: $base/$name.tar.gz"
  curl -sSfL -o "$tmp/SHA256SUMS.txt" "$base/SHA256SUMS.txt" || die "could not download SHA256SUMS.txt"

  expected=$(awk -v f="$name.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS.txt")
  [ -n "$expected" ] || die "$name.tar.gz is not listed in SHA256SUMS.txt"
  actual=$(cd "$tmp" && sum "$name.tar.gz" | awk '{ print $1 }')
  [ "$expected" = "$actual" ] || die "checksum mismatch for $name.tar.gz: the download is damaged or was tampered with; nothing was installed"

  tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
  [ -f "$tmp/$name/talecraft" ] || die "the archive has no talecraft binary"
  mkdir -p "$dir"
  # Install via a temporary name, then rename: a running talecraft is never half-written.
  cp "$tmp/$name/talecraft" "$dir/.talecraft.new"
  chmod 755 "$dir/.talecraft.new"
  mv -f "$dir/.talecraft.new" "$dir/talecraft"
fi

say "Installed talecraft to $dir/talecraft"
# A start menu entry on Linux desktops (`talecraft menu --remove` takes it away).
if [ "$(uname -s)" = Linux ] && [ -z "${TALECRAFT_NO_MENU:-}" ]; then
  "$dir/talecraft" menu >/dev/null 2>&1 && say "Added Talecraft to your start menu." || true
fi
case ":$PATH:" in
  *":$dir:"*) say "Run: talecraft" ;;
  *) say "$dir is not on your PATH. Add it, e.g.:"
     say "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.profile"
     say "then open a new terminal and run: talecraft" ;;
esac
