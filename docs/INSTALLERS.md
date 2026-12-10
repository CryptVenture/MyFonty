# Installing MyFonty

Downloads are on the [Releases page](https://github.com/CryptVenture/MyFonty/releases). Every release has
the same set of files; pick the row that matches you. Replace `X.Y.Z` with the version.

| You use | Download | How |
|---|---|---|
| **macOS** (Apple silicon and Intel) | `MyFonty_X.Y.Z_universal.dmg` | Open it, drag MyFonty to Applications. Needs macOS 10.15 or newer. |
| **Windows 10/11** | `MyFonty_X.Y.Z_x64-setup.exe` | Run it. Installs for your user only, no administrator rights. |
| Windows, IT deployment | `MyFonty_X.Y.Z_x64_en-US.msi` | `msiexec /i MyFonty_X.Y.Z_x64_en-US.msi /qn`. Per-machine. |
| **Ubuntu, Debian, Mint, Pop!_OS** (GNOME, KDE, ...) | `myfonty-desktop_X.Y.Z_amd64.deb` | `sudo apt install ./myfonty-desktop_X.Y.Z_amd64.deb` |
| **Fedora, RHEL, openSUSE** (GNOME, KDE, ...) | `myfonty-desktop-X.Y.Z-1.x86_64.rpm` | `sudo dnf install ./myfonty-desktop-X.Y.Z-1.x86_64.rpm` (openSUSE: `zypper install`) |
| **Any other Linux desktop** | `myfonty-desktop_X.Y.Z_amd64.AppImage` | `chmod +x` it and run it. No install, no menu entry unless you use an AppImage manager. |
| **Terminal only** (macOS, Linux, Windows) | `myfonty-X.Y.Z-<platform>.tar.gz` / `.zip` | Contains `myfonty`, man pages, shell completions and licences. |
| Terminal, Debian family / Fedora family | `myfonty_X.Y.Z-1_<arch>.deb`, `myfonty-X.Y.Z-1.<arch>.rpm` | CLI only; man page and completions are installed. |

`<platform>` is `universal-apple-darwin`, `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`,
`x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc` (experimental). The Linux CLI archives are statically
linked and run on any distribution.

The Linux app packages are built on Ubuntu 22.04: they need glibc 2.35+ and WebKitGTK 4.1 (Ubuntu 22.04+,
Debian 12+, Fedora 38+). Arm64 Linux app packages exist only for releases built after the repository became
public (free Arm runners); otherwise use the arm64 CLI. The app and CLI are separate packages
(`myfonty-desktop` and `myfonty`) and can be installed together; the app only *recommends* the CLI.
Desktop integration (launcher entry with icon, `.myfonty` file type, GNOME Software / KDE Discover listing)
comes with the `.deb`/`.rpm`; the AppImage does not register a file type.

## One-line CLI installer (optional)

```sh
curl -fsSL https://github.com/CryptVenture/MyFonty/releases/latest/download/install.sh | sh
```
```powershell
irm https://github.com/CryptVenture/MyFonty/releases/latest/download/install.ps1 | iex
```

They download the right archive, **verify its SHA-256 against `SHA256SUMS`**, and install for the current user
only (`~/.local/bin`, or `%LOCALAPPDATA%\MyFonty\bin` with `-AddToPath`). No `sudo`, no profile edits; they
print what they did. Prefer to read first: download `install.sh`, read it, run `sh install.sh --version X.Y.Z`.

## Package managers

Templates live in `packaging/` and are attached to each release as `myfonty-X.Y.Z-package-manifests.tar.gz`
with the version and hashes filled in. They are **not published to any registry yet** (see
[RELEASING.md](RELEASING.md)): Homebrew formula and cask, winget manifests, a Scoop manifest. A Flatpak draft is in
`packaging/flatpak/` (experimental, not built by CI).

## Verify what you downloaded

```sh
sha256sum -c SHA256SUMS --ignore-missing      # macOS: shasum -a 256 -c SHA256SUMS --ignore-missing
```
```powershell
(Get-FileHash .\MyFonty_X.Y.Z_x64-setup.exe -Algorithm SHA256).Hash   # compare with SHA256SUMS
```

Releases also carry a GitHub build-provenance attestation (SLSA) for every file when the repository allows it.
Check it with the GitHub CLI: `gh attestation verify <file> --repo CryptVenture/MyFonty`. It proves which
workflow run built the file from which commit. (Attestations need a public repository, or GitHub Enterprise
Cloud for private ones; early releases may not have them.)

## First run of unsigned builds

Code signing costs money and needs maintainer credentials, so a release can be **unsigned** (the release notes and
`docs/RELEASING.md` say whether it is). Unsigned does not mean tampered: verify the checksum above.

* **macOS** (ad-hoc signed, not notarised): the first launch is blocked with "cannot be opened". On macOS 15+ open
  System Settings > Privacy & Security and press **Open Anyway**; on older versions right-click MyFonty.app, choose
  **Open**, then **Open** again. A message that the app is "damaged" with only a **Move to Bin** button means the
  bundle is not signed at all (a bug, please report it). Terminal alternative: `xattr -dr com.apple.quarantine /Applications/MyFonty.app`. The CLI from `install.sh` is not quarantined;
  for a browser-downloaded archive run `xattr -d com.apple.quarantine myfonty`.
* **Windows** (not signed): SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**.
  Reputation builds up over downloads only for signed releases. If your organisation blocks it, use the MSI via
  your deployment tool or build from source.
* **Linux**: nothing to bypass. Package signatures are not provided yet; use the checksums.

## Uninstalling

* macOS: delete `MyFonty.app`; settings live in `~/Library/Application Support/dev.myfonty.app`.
* Windows: Settings > Apps > MyFonty (NSIS), or `msiexec /x` / Apps for the MSI. Or run `uninstall.exe` in `%LOCALAPPDATA%\MyFonty`.
* Debian family: `sudo apt remove myfonty-desktop myfonty`. Fedora family: `sudo dnf remove myfonty-desktop myfonty`.
* AppImage: delete the file. CLI archive / installer: delete `myfonty` (and `~/.local/share/man/man1/myfonty*.1`, completion files).

## Building from source

`cargo install --path crates/myfonty-cli --locked` for the CLI; for the app see [DESKTOP.md](DESKTOP.md).
Licences of all bundled dependencies are in `THIRD-PARTY-LICENSES.txt` (inside every archive and installer;
`/usr/share/doc/myfonty*/` on Linux). The app bundles no fonts or images other than its own icon.
