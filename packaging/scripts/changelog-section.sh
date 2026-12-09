#!/usr/bin/env bash
# Prints the body of the "## [VERSION]" section of docs/CHANGELOG.md. Usage: changelog-section.sh X.Y.Z
set -euo pipefail
cd "$(dirname "$0")/../.."
v="${1:?usage: changelog-section.sh X.Y.Z}"
awk -v v="$v" '
  index($0, "## [" v "]") == 1 { on = 1; next }
  on && /^## \[/ { exit }
  on { print }
' docs/CHANGELOG.md | sed -e :a -e '/^[[:space:]]*$/{$d;N;ba' -e '}' | sed '/./,$!d'
