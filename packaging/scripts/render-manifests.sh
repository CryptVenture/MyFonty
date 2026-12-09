#!/usr/bin/env bash
# Fills version + SHA-256 into the Homebrew / winget / scoop templates.
# usage: render-manifests.sh VERSION SHA256SUMS_FILE [OUTDIR=dist-release/manifests]
# Output files are ready to copy into a tap / bucket / winget-pkgs PR (see docs/RELEASING.md).
set -euo pipefail
cd "$(dirname "$0")/.."
version="${1:?usage: render-manifests.sh VERSION SHA256SUMS [OUTDIR]}"; sums="${2:?}"; out="${3:-../dist-release/manifests}"
sum() { awk -v f="$1" '$2 == f || $2 == "*" f { print $1 }' "$sums" | head -n1; }
need() { local h; h=$(sum "$1"); [ -n "$h" ] || { echo "no checksum for $1 in $sums" >&2; exit 1; }; echo "$h"; }
mkdir -p "$out/winget"
date_iso=$(date -u +%F)
fill() { # template -> stdout
  sed -e "s/@VERSION@/$version/g" -e "s/@DATE@/$date_iso/g" \
      -e "s/@SHA_CLI_MAC@/$SHA_CLI_MAC/g" -e "s/@SHA_CLI_LINUX_X64@/$SHA_CLI_LINUX_X64/g" \
      -e "s/@SHA_CLI_LINUX_ARM64@/$SHA_CLI_LINUX_ARM64/g" -e "s/@SHA_CLI_WIN@/$SHA_CLI_WIN/g" \
      -e "s/@SHA_DMG@/$SHA_DMG/g" -e "s/@SHA_NSIS@/$SHA_NSIS/g" "$1"
}
SHA_CLI_MAC=$(need "myfonty-$version-universal-apple-darwin.tar.gz")
SHA_CLI_LINUX_X64=$(need "myfonty-$version-x86_64-unknown-linux-musl.tar.gz")
SHA_CLI_LINUX_ARM64=$(need "myfonty-$version-aarch64-unknown-linux-musl.tar.gz")
SHA_CLI_WIN=$(need "myfonty-$version-x86_64-pc-windows-msvc.zip")
SHA_DMG=$(need "MyFonty_${version}_universal.dmg")
SHA_NSIS=$(need "MyFonty_${version}_x64-setup.exe")
fill homebrew/myfonty.rb > "$out/myfonty.rb"
fill homebrew/myfonty-desktop.rb > "$out/myfonty-desktop.rb"
fill scoop/myfonty.json > "$out/myfonty.json"
for f in winget/*.yaml; do fill "$f" > "$out/winget/$(basename "$f")"; done
echo "rendered into $out"; ls -R "$out"
