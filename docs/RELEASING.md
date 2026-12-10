# Releasing

A release is a version tag. Pushing `vX.Y.Z` runs `.github/workflows/release.yml`, which verifies, builds, tests and
signs (if configured) every installer, then creates a **draft** GitHub release. A maintainer reads the draft and
clicks **Publish**; nothing publishes by itself. End-user instructions are in [INSTALLERS.md](INSTALLERS.md).

## 1. Cut a release

1. `main` is green and the tree is clean. Choose `X.Y.Z` ([SemVer](https://semver.org/); pre-1.0 a minor bump may break).
2. Bump the version in **both** manifests: `[workspace.package] version` in `Cargo.toml` and `version` in
   `apps/desktop/src-tauri/Cargo.toml`. (`tauri.conf.json` has no version; Tauri uses the Cargo one. If you ever add
   one it must match.) Refresh both lock files (`cargo build --workspace` and
   `cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml`) and commit them.
3. In [CHANGELOG.md](CHANGELOG.md) rename `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD` and add a new empty
   `## [Unreleased]`. That section becomes the release notes and the AppStream `<releases>` entry.
4. Check locally: `packaging/scripts/check-versions.sh vX.Y.Z` (prints the version when tag, both Cargo.toml files, both
   lock files, `tauri.conf.json` and the changelog agree) and the usual `cargo fmt/clippy/test`.
5. **Dry run first** (see 4): Actions > Release > *Run workflow* on the release branch, `dry_run` = true.
6. Merge, then tag the merge commit: `git tag -a vX.Y.Z -m "MyFonty X.Y.Z" && git push origin vX.Y.Z`.
7. Approve the `release` environment when the `publish` job asks. Open *Releases*, check the draft (notes, asset list,
   `SHA256SUMS`), install one build per platform (checklist below), then **Publish release**.

Never move or delete a published tag. Fix forward with a patch version and say so in the changelog.

## 2. What the pipeline does

| Job | Does |
|---|---|
| `plan` | tag = workspace = desktop version = changelog section (`packaging/scripts/check-versions.sh`); decides publish / Arm runners; extracts the release notes |
| `ci` | the whole `ci.yml` (fmt, clippy, tests on 3 OSes with python/fontTools/OTS and `hb-shape` installed on each (see TESTING.md, "CI environment"), MSRV, rustdoc, desktop app, cargo-deny) via `workflow_call` |
| `audit` | `cargo audit` on both lock files |
| `assets` | `cargo about` THIRD-PARTY-LICENSES for CLI and desktop (fails on a licence not in `packaging/licenses/about.toml`, kept equal to `deny.toml`), man pages and completions from the CLI |
| `cli` | static CLI archives for macOS universal, Linux x86_64 and aarch64 (musl, via cargo-zigbuild), Windows x64 and arm64 (arm64 experimental), CLI-only `.deb`/`.rpm` for Linux |
| `desktop`, `desktop-arm` | macOS universal `.dmg`; Windows NSIS + MSI; Linux `.deb`, `.rpm`, `.AppImage` (Arm64 only on free Arm runners) |
| `smoke-*` | installs the artifacts and runs them: `myfonty --version`, `build` + `validate` on `packaging/smoke/`; macOS dmg mount + `Info.plist` keys; Linux packages in clean Debian 12, Ubuntu 22.04/24.04 and Fedora containers with `desktop-file-validate`, `appstreamcli validate --no-net`, `ldd`; Windows silent NSIS and MSI install + uninstall |
| `bundle` | `SHA256SUMS`, release notes with the "which file" table, Homebrew/winget/Scoop manifests with filled version and hashes; stored as workflow artifact `release-bundle` (also on dry runs) |
| `publish` | real tags only, `release` environment, the only job with `contents: write`, `id-token: write`, `attestations: write`: build-provenance attestation, then creates or updates the **draft** release |

Design choices: Linux packages build on `ubuntu-22.04` (oldest runner with WebKitGTK 4.1; older glibc means they run on
more distributions). macOS builds on `macos-latest` (Apple silicon; GitHub retires the pinned `macos-14` image, which then fails with "configuration is not supported") for both architectures. The Tauri CLI (`cargo tauri build`)
is called directly rather than `tauri-action`, so no third-party action ever receives a token or can publish.
The Linux CLI uses musl so one tarball works everywhere (the dependency tree is pure Rust). Third-party actions are pinned
to commit SHAs; Dependabot updates them weekly (workflows and `.github/actions/*`).

Private and public repositories use the same files. Differences: free Arm runners and artifact attestations exist for
public repositories only (attestation is `continue-on-error`; Arm legs appear automatically once the repo is public, or
set the repository variable `ENABLE_ARM_RUNNERS=true` if you have Arm runners); Environments with required reviewers need a
paid plan on private repositories, otherwise the `release` environment just exists without a gate.

## 3. One-time repository setup

* Settings > Environments > **release**: add required reviewers (yourself); optionally restrict to tags `v*`.
* Settings > Actions > General: workflow permissions "Read repository contents" (the workflow raises them per job).
* Settings > Rules: protect tags `v*` (no deletes or force pushes).
* Secrets below, only the ones you have. Without them the build is unsigned and **says so in the log**.

### Secrets and variables

| Name | Used for |
|---|---|
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | macOS code signing |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | notarisation (Apple ID + app-specific password) |
| `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8` | notarisation with an App Store Connect API key instead (contents of the `.p8`) |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Authenticode with a `.pfx` (base64) |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` + variables `TRUSTED_SIGNING_ENDPOINT`, `TRUSTED_SIGNING_ACCOUNT`, `TRUSTED_SIGNING_PROFILE` | Azure Trusted Signing instead of a pfx |
| variable `ENABLE_ARM_RUNNERS` | `true` to build Arm64 Linux packages in a private repo that has Arm runners |

**macOS.** Join the Apple Developer Program, create a *Developer ID Application* certificate (Xcode > Settings > Accounts >
Manage Certificates), export it from Keychain Access as `.p12`; `base64 -i cert.p12 | pbcopy` is `APPLE_CERTIFICATE`.
`APPLE_SIGNING_IDENTITY` is the certificate name (`security find-identity -v -p codesigning`). Create an app-specific
password at appleid.apple.com (`APPLE_PASSWORD`). Tauri signs with the hardened runtime, notarises and staples the app
inside the dmg. Verify: `codesign --verify --deep --strict MyFonty.app`, `spctl -a -vv MyFonty.app`,
`xcrun stapler validate MyFonty_X.Y.Z_universal.dmg`. The CLI binary in the tarball is **not** signed (users of
`install.sh` or Homebrew are unaffected; Homebrew installs unsigned binaries after an ad-hoc signature).

**Windows.** Options: (a) Azure Trusted Signing (cheap, cloud key, SmartScreen trust quickly; needs an Azure identity
validation), (b) an OV/EV certificate exported as `.pfx` (EV certificates usually live on hardware tokens and cannot be
exported; use the vendor's cloud signing instead), (c) none: SmartScreen warns until reputation builds. `.pfx` to secret:
`[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))`. Signatures are timestamped (DigiCert) so they outlive the
certificate. The CLI `.exe` in the zip is not signed.

**Linux.** No signing needed. For GPG signatures add a signing step to `bundle` (not wired).

## 4. Dry run and the first-run checklist

Run **before the first real tag** and after changing any packaging file: Actions > Release > Run workflow, branch of your
choice, `dry_run` = true (default). Everything builds and is tested; download the `release-bundle` artifact and inspect.

- [ ] `plan`: versions agree (on a dry run a missing changelog section is only a warning).
- [ ] `assets`: cargo-about passes (a new dependency licence may need adding to `about.toml` **and** `deny.toml`).
- [ ] `cli`: all five legs; zigbuild musl legs link; `windows-arm64` may fail (experimental, ignorable).
- [ ] `desktop`: dmg, NSIS exe, MSI, deb, rpm, AppImage all produced. If the MSI step fails on `licenseFile`
  (WiX wants RTF), move the Windows-only `licenseFile` in `tauri.windows.conf.json` under `bundle.windows.nsis` only.
- [ ] `smoke-linux`: `desktop-file-validate` and `appstreamcli validate --no-net` pass; `ldd` finds all libraries.
- [ ] `smoke-windows`: install dir is `%LOCALAPPDATA%\MyFonty` and the MSI installs to `%ProgramFiles%\MyFonty` (adjust the
  checks in `release.yml` if Tauri names differ).
- [ ] Manually on real machines: macOS opens the dmg app (right-click Open if unsigned); Windows install, Start Menu entry, uninstall;
  GNOME and KDE show the launcher with icon and the app appears in GNOME Software / Discover after `sudo appstreamcli refresh-cache`;
  double-clicking a `.myfonty` file opens MyFonty (the app must handle the file path argument; check `docs/DESKTOP.md`);
  `man myfonty` and tab completion work after the CLI `.deb`/`.rpm`.
- [ ] Then the same with a real tag: approve `release`, check the draft, publish.

## 5. After publishing: package managers (optional, not automated)

`myfonty-X.Y.Z-package-manifests.tar.gz` (attached to every release) holds ready-to-submit files.

* **Homebrew**: create a repo `CryptVenture/homebrew-tap`, copy `myfonty.rb` to `Formula/` and `myfonty-desktop.rb` to `Casks/`,
  push. Users: `brew install cryptventure/tap/myfonty`, `brew install --cask cryptventure/tap/myfonty-desktop`. Run
  `brew audit --strict --new` and `brew test myfonty` first. (homebrew-core needs notability and a source build.)
* **winget**: copy `winget/*.yaml` to `manifests/c/CryptVenture/MyFonty/X.Y.Z/` in a fork of `microsoft/winget-pkgs`, run
  `winget validate` and open a PR (or use `wingetcreate update`). The NSIS installer is per-user (`Scope: user`).
* **Scoop**: put `myfonty.json` in a bucket repo (`bucket/`); `autoupdate` is already configured.
* **Flathub**: `packaging/flatpak/dev.myfonty.app.yml` is an untested draft. Needs a verified app id (own `myfonty.dev`, or
  switch the id everywhere to `io.github.cryptventure.MyFonty`), screenshots, generated cargo sources and a `.desktop` file
  named after the app id. See https://docs.flathub.org/docs/for-app-authors/submission.
* **AUR / distribution packages**: the `.deb`/`.rpm` here are directly installable but are not distribution-quality
  (no signed repository). Hosting an apt/yum repository is future work.

## 6. Files that make up the pipeline

`.github/workflows/{ci,release}.yml`, `.github/actions/{setup-rust,linux-deps}`, `packaging/` (`scripts/`, `linux/` desktop
template + MIME + metainfo, `licenses/` cargo-about config, `smoke/` fixture, `homebrew/`, `winget/`, `scoop/`, `flatpak/`,
`install.sh`, `install.ps1`), `apps/desktop/src-tauri/{tauri.conf.json,tauri.linux.conf.json,tauri.windows.conf.json,tauri.bundle.conf.json,Info.plist}`
and the `[package.metadata.deb]` / `[package.metadata.generate-rpm]` tables in `crates/myfonty-cli/Cargo.toml`.
The app id `dev.myfonty.app` is set once in `tauri.conf.json` (`identifier`) and mirrored in the metainfo/MIME file names;
change all three together. Local packaging: `packaging/scripts/prepare-bundle.sh && (cd apps/desktop/src-tauri && cargo tauri build --config tauri.bundle.conf.json)`.
