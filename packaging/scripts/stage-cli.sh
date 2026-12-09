#!/usr/bin/env bash
# Builds the CLI release archive from an already built binary.
# usage: stage-cli.sh VERSION TARGET_TRIPLE BINARY [OUTDIR=dist-release]
# Needs target/assets (gen-cli-assets.sh) and packaging/licenses/out (gen-licenses.sh).
# Layout:  myfonty-VERSION-TRIPLE/{myfonty[.exe],LICENSE,THIRD-PARTY-LICENSES.txt,README.md,man/,completions/}
set -euo pipefail
cd "$(dirname "$0")/../.."
version="${1:?}"; triple="${2:?}"; binary="${3:?}"; outdir="${4:-dist-release}"
name="myfonty-${version}-${triple}"
stage="$outdir/stage/$name"
rm -rf "$stage"; mkdir -p "$stage/man" "$stage/completions" "$outdir"
exe=myfonty; case "$triple" in *windows*) exe=myfonty.exe ;; esac
cp "$binary" "$stage/$exe"
cp LICENSE README.md "$stage/"
cp packaging/licenses/out/THIRD-PARTY-LICENSES-cli.txt "$stage/THIRD-PARTY-LICENSES.txt"
cp target/assets/man/*.1 "$stage/man/"
cp target/assets/completions/* "$stage/completions/"
case "$triple" in
  *windows*)
    rm -f "$stage/man"/*.1 && rmdir "$stage/man"   # man pages are useless on Windows
    (cd "$outdir/stage" && if command -v 7z >/dev/null; then 7z a -tzip -bd "../$name.zip" "$name" >/dev/null; else zip -qr "../$name.zip" "$name"; fi)
    echo "$outdir/$name.zip" ;;
  *)
    # Reproducible-ish: fixed owner, sorted names.
    tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$outdir/$name.tar.gz" -C "$outdir/stage" "$name" 2>/dev/null ||
      tar -czf "$outdir/$name.tar.gz" -C "$outdir/stage" "$name"
    echo "$outdir/$name.tar.gz" ;;
esac
