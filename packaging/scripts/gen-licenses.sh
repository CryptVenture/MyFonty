#!/usr/bin/env bash
# Generates THIRD-PARTY-LICENSES for both deliverables with cargo-about (fails on any licence not
# accepted in packaging/licenses/about.toml). Needs: cargo install cargo-about --locked
# Output: packaging/licenses/out/THIRD-PARTY-LICENSES-{cli,desktop}.txt
set -euo pipefail
cd "$(dirname "$0")/../.."
out=packaging/licenses/out
mkdir -p "$out"
cargo about generate --locked -c packaging/licenses/about.toml \
  --manifest-path crates/myfonty-cli/Cargo.toml packaging/licenses/about.hbs -o "$out/THIRD-PARTY-LICENSES-cli.txt"
cargo about generate --locked -c packaging/licenses/about.toml \
  --manifest-path apps/desktop/src-tauri/Cargo.toml packaging/licenses/about.hbs -o "$out/THIRD-PARTY-LICENSES-desktop.txt"
wc -c "$out"/THIRD-PARTY-LICENSES-*.txt
