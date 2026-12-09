#!/usr/bin/env bash
# Fails when the release version is not identical everywhere. Usage: check-versions.sh [vX.Y.Z]
# Prints the version on stdout when everything agrees.
set -euo pipefail
cd "$(dirname "$0")/../.."

ws=$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' Cargo.toml | head -n1)
app=$(sed -n '/^\[package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' apps/desktop/src-tauri/Cargo.toml | head -n1)
conf=$(python3 -c 'import json;print(json.load(open("apps/desktop/src-tauri/tauri.conf.json")).get("version",""))')
rc=0
note() { echo "::error::$*" >&2; rc=1; }

[ -n "$ws" ] || note "no [workspace.package] version in Cargo.toml"
[ "$app" = "$ws" ] || note "desktop Cargo.toml version '$app' != workspace version '$ws'"
# tauri.conf.json may omit `version` (then Tauri uses the Cargo.toml one, which is what we want).
if [ -n "$conf" ] && [ "$conf" != "$ws" ]; then note "tauri.conf.json version '$conf' != workspace version '$ws'"; fi
# Lock files must already record the version (they are built with --locked).
grep -A1 '^name = "myfonty-cli"$' Cargo.lock | grep "version = \"$ws\"" >/dev/null || note "Cargo.lock does not record myfonty-cli $ws"
grep -A1 '^name = "myfonty-desktop"$' apps/desktop/src-tauri/Cargo.lock | grep "version = \"$ws\"" >/dev/null ||
  note "apps/desktop/src-tauri/Cargo.lock does not record myfonty-desktop $ws"
if ! grep -Eq "^## \[$(printf '%s' "$ws" | sed 's/[.]/\\./g')\]" docs/CHANGELOG.md; then
  # Dry runs of an unreleased tree may set ALLOW_UNRELEASED=1 (the changelog section is then only a warning).
  if [ "${ALLOW_UNRELEASED:-0}" = 1 ]; then echo "::warning::docs/CHANGELOG.md has no '## [$ws]' section" >&2
  else note "docs/CHANGELOG.md has no '## [$ws]' section"; fi
fi
if [ $# -ge 1 ]; then
  [ "${1#v}" = "$ws" ] || note "tag '$1' != workspace version '$ws'"
fi
[ "$rc" = 0 ] || exit 1
echo "$ws"
