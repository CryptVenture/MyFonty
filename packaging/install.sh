#!/bin/sh
# MyFonty CLI installer for macOS and Linux (optional convenience; see docs/INSTALLERS.md).
#
#   curl -fsSL https://github.com/CryptVenture/MyFonty/releases/latest/download/install.sh | sh
#   sh install.sh --version 0.1.0 --dir "$HOME/bin"
#
# Downloads the release archive for this machine, verifies its SHA-256 against the release's
# SHA256SUMS, and installs the `myfonty` binary (plus man pages and shell completions) for the current
# user only. It never uses sudo and never edits your shell profile; it tells you what to do instead.
set -eu

REPO="${MYFONTY_REPO:-CryptVenture/MyFonty}"
VERSION="${MYFONTY_VERSION:-}"
BIN_DIR="${MYFONTY_INSTALL_DIR:-$HOME/.local/bin}"
SHARE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"

usage() { echo "usage: install.sh [--version X.Y.Z] [--dir BIN_DIR]"; }
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift 2 ;;
    --dir) BIN_DIR="${2:?--dir needs a value}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "'$1' is required"; }
need curl; need tar; need uname; need mktemp

case "$(uname -s)" in
  Darwin) triple="universal-apple-darwin" ;;
  Linux)
    case "$(uname -m)" in
      x86_64|amd64) triple="x86_64-unknown-linux-musl" ;;
      aarch64|arm64) triple="aarch64-unknown-linux-musl" ;;
      *) die "unsupported CPU: $(uname -m)" ;;
    esac ;;
  *) die "unsupported OS: $(uname -s) (Windows: use install.ps1)" ;;
esac

if [ -z "$VERSION" ]; then
  url=$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") || die "cannot find the latest release"
  VERSION="${url##*/v}"
fi
VERSION="${VERSION#v}"
[ -n "$VERSION" ] || die "could not determine the version"

name="myfonty-$VERSION-$triple"
base="https://github.com/$REPO/releases/download/v$VERSION"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT INT TERM

say "Downloading $name.tar.gz ..."
curl -fsSL -o "$tmp/$name.tar.gz" "$base/$name.tar.gz" || die "download failed: $base/$name.tar.gz"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" || die "download failed: $base/SHA256SUMS"

expected=$(awk -v f="$name.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS" | head -n 1)
[ -n "$expected" ] || die "$name.tar.gz is not listed in SHA256SUMS"
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$tmp/$name.tar.gz" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then actual=$(shasum -a 256 "$tmp/$name.tar.gz" | awk '{print $1}')
else die "need sha256sum or shasum to verify the download"; fi
[ "$expected" = "$actual" ] || die "checksum mismatch for $name.tar.gz (expected $expected, got $actual); nothing installed"
say "Checksum OK ($actual)"

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
src="$tmp/$name"
[ -x "$src/myfonty" ] || die "archive does not contain myfonty"

mkdir -p "$BIN_DIR"
install -m 755 "$src/myfonty" "$BIN_DIR/myfonty"
say "Installed $BIN_DIR/myfonty"
if [ -d "$src/man" ]; then
  mkdir -p "$SHARE_DIR/man/man1"; cp "$src"/man/*.1 "$SHARE_DIR/man/man1/"; say "Installed man pages in $SHARE_DIR/man/man1"
fi
if [ -d "$src/completions" ]; then
  mkdir -p "$SHARE_DIR/bash-completion/completions" "$SHARE_DIR/fish/vendor_completions.d" "$SHARE_DIR/zsh/site-functions"
  cp "$src/completions/myfonty.bash" "$SHARE_DIR/bash-completion/completions/myfonty"
  cp "$src/completions/myfonty.fish" "$SHARE_DIR/fish/vendor_completions.d/myfonty.fish"
  cp "$src/completions/_myfonty" "$SHARE_DIR/zsh/site-functions/_myfonty"
  say "Installed shell completions under $SHARE_DIR (zsh: add $SHARE_DIR/zsh/site-functions to fpath)"
fi
"$BIN_DIR/myfonty" --version || true
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) say "Note: $BIN_DIR is not on your PATH. Add this to your shell profile:  export PATH=\"$BIN_DIR:\$PATH\"" ;;
esac
if [ "$(uname -s)" = Darwin ]; then
  say "macOS: if Gatekeeper blocks the binary, run:  xattr -d com.apple.quarantine \"$BIN_DIR/myfonty\"  (curl downloads are normally not quarantined)"
fi
