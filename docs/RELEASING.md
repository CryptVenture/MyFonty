# Releasing

Releases are cut from `main` by pushing a version tag. The `Release` workflow
(`.github/workflows/release.yml`) does the building and uploads everything to a **draft** GitHub
release; a maintainer reviews the draft and publishes it.

## 1. Prepare

1. Make sure `main` is green (CI workflow) and the tree is clean.
2. Choose the version `X.Y.Z` ([Semantic Versioning](https://semver.org/); pre-1.0, a minor bump may
   break the config format or CLI).
3. Bump the version in **both** places; the release workflow refuses to run if they and the tag
   disagree:
   * `[workspace.package] version` in the root `Cargo.toml`
   * `version` in `apps/desktop/src-tauri/Cargo.toml` (it lives in its own workspace and cannot inherit)
4. Refresh lock files: `cargo update -w` is not needed; just run `cargo build --workspace` and
   `cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml` so both `Cargo.lock` files record the
   new version, and commit them.
5. Update [CHANGELOG.md](CHANGELOG.md): rename `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD`, add a
   fresh empty `## [Unreleased]` above it and fix the compare links at the bottom. The release workflow
   copies this section into the release notes.
6. Check the MSRV (`rust-version` in the root `Cargo.toml`) still matches reality: the CI `MSRV` job
   builds with exactly that toolchain.
7. Run the full local check: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
   (with `MYFONTY_PYTHON` pointing at a virtualenv containing `fonttools brotli opentype-sanitizer`
   to include the cross-validation tests).
8. Commit: `git commit -am "Release vX.Y.Z"` and open/merge the pull request.

## 2. Tag and publish

```sh
git checkout main && git pull
git tag -a vX.Y.Z -m "MyFonty X.Y.Z"
git push origin vX.Y.Z
```

The workflow then:

| Job | Output |
|---|---|
| `prepare` | verifies tag = workspace version = desktop version; creates the draft release (notes from the changelog) |
| `cli` | `myfonty-X.Y.Z-{linux-x64,linux-arm64,macos-universal,windows-x64}` as `.tar.gz` (`.zip` on Windows) plus a `.sha256` each; the archive also contains LICENSE, README and the key docs |
| `desktop` | Tauri bundles: macOS `.dmg` + `.app.tar.gz` (universal), Windows `.msi` and NSIS `.exe`, Linux `.deb`, `.rpm`, `.AppImage` |
| `checksums` | `SHA256SUMS.txt` covering every asset |

When it is green: open **Releases**, read the draft, check the asset list and notes, install one build
on each platform if you can (see below), then press **Publish release**. To rebuild a tag (for example
after fixing the workflow), use *Run workflow* with the tag name; existing assets are replaced.

After publishing: bump `main` to the next development version if you use `-dev` versions, and announce.

## 3. Signing and notarisation

Unsigned builds work. They cause warnings (macOS Gatekeeper, Windows SmartScreen), so sign for any
public distribution. The workflow signs automatically when the secrets below exist and prints a notice
when they do not.

### macOS (Developer ID + notarisation)

Requires an Apple Developer Program membership.

1. Create a *Developer ID Application* certificate (Xcode > Settings > Accounts > Manage
   Certificates, or the developer portal), export it from Keychain Access as `.p12` with a password.
2. Create an app-specific password at <https://appleid.apple.com> for notarisation.
3. Add repository secrets (*Settings > Secrets and variables > Actions*):

   | Secret | Value |
   |---|---|
   | `APPLE_CERTIFICATE` | `base64 -i certificate.p12 \| pbcopy` |
   | `APPLE_CERTIFICATE_PASSWORD` | password of the `.p12` |
   | `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Example Ltd (TEAMID1234)` |
   | `APPLE_ID` | Apple ID e-mail |
   | `APPLE_PASSWORD` | the app-specific password |
   | `APPLE_TEAM_ID` | the 10-character team id |

Tauri signs with the hardened runtime and submits to the notary service, then staples the ticket.
Verify locally: `codesign --verify --deep --strict --verbose=2 MyFonty.app`, `spctl -a -vv MyFonty.app`
and `xcrun stapler validate MyFonty.dmg`. The command-line binary in the `.tar.gz` is **not**
signed by default; users may need `xattr -d com.apple.quarantine myfonty` (or install via a package
manager once available). To sign it too, add a `codesign` + `notarytool` step to the `cli` job's
`macos-universal` leg using the same certificate.

### Windows

Windows signing needs a code-signing certificate; the options differ in how the key is held, so it is
configured in `apps/desktop/src-tauri/tauri.conf.json` rather than hard-wired:

* **Azure Trusted Signing** (cheapest, cloud-held key): set `bundle.windows.signCommand` to the
  `trusted-signing-cli` invocation, and provide `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TENANT_ID`
  as repository secrets.
* **OV/EV certificate in a `.pfx`** (only for non-HSM certificates): import it in a workflow step,
  and set `bundle.windows.certificateThumbprint`, `digestAlgorithm = "sha256"` and a `timestampUrl`.
* **Hardware token / cloud HSM:** use `signCommand` with the vendor's tool.

Always timestamp signatures so they stay valid after the certificate expires. SmartScreen reputation
builds up over downloads for OV certificates; EV and Trusted Signing are trusted faster. The CLI `.exe`
inside the `.zip` can be signed with the same tool in a step before packaging.

### Linux

No signing is required to run the packages. Publish the `SHA256SUMS.txt` (done) and, if you want
detached signatures, sign it with a maintainer GPG key: `gpg --armor --detach-sign SHA256SUMS.txt`.

* `.deb`: `sudo apt install ./myfonty_X.Y.Z_amd64.deb`
* `.rpm`: `sudo dnf install ./myfonty-X.Y.Z-1.x86_64.rpm`
* `.AppImage`: `chmod +x MyFonty_X.Y.Z_amd64.AppImage && ./MyFonty_X.Y.Z_amd64.AppImage`
* CLI: extract the `.tar.gz` and put `myfonty` on the `PATH`.

The Linux desktop bundles are built on Ubuntu 22.04 so that they run on distributions with
`glibc >= 2.35` and WebKitGTK 4.1. A Flatpak or distribution packages can be added later.

## 4. Smoke-test checklist (per platform)

- [ ] `myfonty --version` prints the new version; `myfonty build tests/fixtures/mini -o out -f all`
  succeeds and `myfonty validate out/*.ttf out/*.otf` is clean.
- [ ] The desktop app opens, loads `tests/fixtures/mini`, builds, and the Test view renders text.
- [ ] The built TTF/OTF installs and appears in a text editor; the WOFF2 loads from the specimen page.
- [ ] macOS: `spctl -a -vv` says *accepted / Notarized Developer ID* (if signing is configured).
- [ ] Windows: the installer shows the publisher (if signing is configured).

## 5. Fixing a bad release

Do not move or delete a published tag. Unpublish (convert back to draft) or delete the GitHub
release if needed, fix forward in a patch version (`X.Y.Z+1`), and note the problem in the changelog.
Yanking from crates.io is not applicable yet because the crates are not published.
