#!/usr/bin/env bash
# Builds the GitHub release body: changelog section + "which file do I download" table.
# usage: render-notes.sh VERSION CHANGELOG_SECTION.md > notes.md
set -euo pipefail
v="${1:?}"; sec="${2:?}"
cat "$sec"
cat <<EOF

---

## Which file do I download?

| You use | Download | Notes |
|---|---|---|
| macOS (Apple silicon and Intel), app | \`MyFonty_${v}_universal.dmg\` | Drag to Applications. Unsigned builds: right-click > Open the first time (see below). |
| Windows 10/11, app | \`MyFonty_${v}_x64-setup.exe\` | Per-user install, no administrator needed. |
| Windows, managed / enterprise | \`MyFonty_${v}_x64_en-US.msi\` | Per-machine install for deployment tools. |
| Ubuntu, Debian, Mint, Pop!_OS (GNOME or KDE) | \`myfonty-desktop_${v}_amd64.deb\` | \`sudo apt install ./myfonty-desktop_${v}_amd64.deb\` |
| Fedora, RHEL, openSUSE (GNOME or KDE) | \`myfonty-desktop-${v}-1.x86_64.rpm\` | \`sudo dnf install ./myfonty-desktop-${v}-1.x86_64.rpm\` |
| Any other Linux desktop | \`myfonty-desktop_${v}_amd64.AppImage\` | \`chmod +x\` and run; no install. |
| Terminal, macOS / Linux / Windows | \`myfonty-${v}-<platform>.tar.gz\` / \`.zip\` | Contains the binary, man pages, completions and licences. |
| Terminal, Debian family / Fedora family | \`myfonty_${v}-1_<arch>.deb\` / \`myfonty-${v}-1.<arch>.rpm\` | CLI only, installs man page and completions. |
| One-line CLI install | \`install.sh\` / \`install.ps1\` | Verifies the checksum, installs per user. |

Arm64 Linux builds are only attached when the release was built on an Arm runner; check the asset list.

## Verify your download

\`\`\`sh
sha256sum -c SHA256SUMS --ignore-missing          # macOS: shasum -a 256 -c SHA256SUMS --ignore-missing
gh attestation verify <file> --repo CryptVenture/MyFonty   # build provenance (if attestations are present)
\`\`\`

## First run of unsigned builds

* **macOS**: if the app is not notarised, Gatekeeper shows "Apple could not verify MyFonty ..." with only Done and
  Move to Bin. Press Done, open System Settings > Privacy & Security, and click Open Anyway next to MyFonty (or run
  \`xattr -cr /Applications/MyFonty.app\` once, then open the app normally).
* **Windows**: SmartScreen may show "Windows protected your PC" for unsigned installers: More info > Run anyway.

Full instructions: docs/INSTALLERS.md.
EOF
