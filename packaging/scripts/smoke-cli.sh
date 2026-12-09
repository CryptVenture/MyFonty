#!/usr/bin/env bash
# Smoke test for a CLI binary: version, build the committed fixture, validate every font.
# usage: smoke-cli.sh PATH/TO/myfonty [EXPECTED_VERSION]
set -euo pipefail
bin="${1:?usage: smoke-cli.sh PATH/TO/myfonty [VERSION]}"
fixture="$(cd "$(dirname "$0")/../smoke" && pwd)"
out=$(mktemp -d)
"$bin" --version | tee "$out/version.txt"
if [ -n "${2:-}" ]; then grep -q "$2" "$out/version.txt" || { echo "version mismatch" >&2; exit 1; }; fi
"$bin" build "$fixture" -o "$out/fonts" -f all
shopt -s nullglob
fonts=("$out"/fonts/*.ttf "$out"/fonts/*.otf)
[ "${#fonts[@]}" -ge 2 ] || { echo "expected a TTF and an OTF" >&2; exit 1; }
"$bin" validate "${fonts[@]}"
"$bin" completions bash >/dev/null
echo "smoke OK: $bin"
