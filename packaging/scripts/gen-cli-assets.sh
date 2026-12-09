#!/usr/bin/env bash
# Generates man pages and shell completions from a built myfonty binary.
# usage: gen-cli-assets.sh PATH/TO/myfonty [OUTDIR=target/assets]
# (Completions and man pages are architecture independent, so a host-runnable binary is enough.)
set -euo pipefail
bin="${1:?usage: gen-cli-assets.sh PATH/TO/myfonty [OUTDIR]}"
out="${2:-target/assets}"
rm -rf "$out"; mkdir -p "$out/man" "$out/completions"
"$bin" man --out "$out/man" >/dev/null
"$bin" completions bash       > "$out/completions/myfonty.bash"
"$bin" completions zsh        > "$out/completions/_myfonty"
"$bin" completions fish       > "$out/completions/myfonty.fish"
"$bin" completions powershell > "$out/completions/_myfonty.ps1"
find "$out" -type f | sort
