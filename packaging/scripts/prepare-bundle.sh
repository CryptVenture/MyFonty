#!/usr/bin/env bash
# Generates everything `cargo tauri build` expects under apps/desktop/src-tauri/resources/
# (git-ignored): LICENSE, THIRD-PARTY-LICENSES.txt, the metainfo with <releases> from the changelog.
# Run it once before every `cargo tauri build --config tauri.bundle.conf.json`; the release workflow does so.
#   SKIP_LICENSES=1  reuse packaging/licenses/out/* (CI generates them once)
set -euo pipefail
cd "$(dirname "$0")/../.."
res=apps/desktop/src-tauri/resources
mkdir -p "$res"
if [ "${SKIP_LICENSES:-0}" != 1 ]; then packaging/scripts/gen-licenses.sh; fi
cp LICENSE "$res/LICENSE"
cp packaging/licenses/out/THIRD-PARTY-LICENSES-desktop.txt "$res/THIRD-PARTY-LICENSES.txt"
python3 packaging/scripts/metainfo-releases.py packaging/linux/dev.myfonty.app.metainfo.xml docs/CHANGELOG.md \
  > "$res/dev.myfonty.app.metainfo.xml"
cp packaging/linux/dev.myfonty.app.xml "$res/dev.myfonty.app.xml"
ls -l "$res"
