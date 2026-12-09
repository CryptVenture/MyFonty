# Security policy

## Reporting a vulnerability

Please report security problems **privately**; do not open a public issue or pull request.

* Preferred: GitHub's private vulnerability reporting for this repository
  (**Security > Report a vulnerability**, <https://github.com/CryptVenture/MyFonty/security/advisories/new>).
* If that is not available to you, contact a maintainer through the address on their GitHub profile and
  ask for a private channel before sending details.

Include the affected version (`myfonty --version`), the platform, a description of the impact and, if
you can, a minimal reproducer (for example the SVG file or folder). We aim to acknowledge a report within
5 working days, to agree on a fix and disclosure timeline with you, and to credit you in the release notes
unless you prefer to stay anonymous. Until a release with the fix is available please keep the details
confidential.

## Supported versions

MyFonty is pre-1.0. Security fixes are made on the latest release and on `main`. Older 0.x releases are
not patched.

## Threat model

MyFonty reads files from a folder you choose and writes font files to a folder you choose. It has no
accounts, servers or telemetry.

**Untrusted input.** SVG files and `myfonty.toml` / JSON project files may come from other people
(downloaded icon sets, a repository you cloned, a project sent to you). The software is designed so that
building such a folder cannot do more than produce wrong output or fail:

* SVG is parsed with a pure-Rust parser. Scripts, event handlers, external references, `<image>` and
  `<use>` links to other files or URLs, `<foreignObject>`, CSS `@import` and fonts are **never executed or
  fetched** (images are counted and ignored, not decoded). Unsupported elements are dropped with a warning (`MF022`).
* The only files read are the `.svg` files inside the selected input folder (and the project file you
  selected). Nothing outside it is opened because of SVG content.
* The only files written are the build outputs inside the output folder, with names derived from the
  font family / `output.basename` after sanitising (no path separators or traversal sequences).
* Resource use is **not yet hard-limited**: there is no file-size or path-complexity cap, so a
  hostile SVG (huge dimensions, millions of segments, very deep nesting) can make a build slow or
  memory hungry. Treat untrusted folders as you would any untrusted document, and report inputs that
  hang, crash or exhaust memory: these are security-relevant bugs and limits are on the hardening list.
* Config files use `deny_unknown_fields`; values are range-checked (units per em, weights, ...).

**No network access.** Neither the library, the CLI nor the desktop app opens a network connection.
There is no update check, no crash reporting and no analytics. (The desktop app is built on Tauri, whose
dependency tree contains HTTP client crates for its development-server tooling; MyFonty's own code does
not use them, the webview loads only bundled files, and the app's content security policy forbids remote
resources.) Generated CSS and specimen pages reference only the font files you produce.

**Memory safety.** The workspace contains no `unsafe` code, and it is written in safe Rust. Third-party
dependencies may use `unsafe` internally; they are limited to well-known, widely used crates and are
audited in CI (see below).

**Desktop app.** The webview runs with a strict CSP (`default-src 'self'`, no inline script, no remote
origins, no `eval`). The UI has no filesystem or shell permissions of its own: it only listens for events
and calls a small, typed set of commands implemented in Rust, which in turn call `myfonty-core`. Text
shown in the UI that originates from files (file names, diagnostics) is escaped or set as text; even if a
case were missed, the CSP blocks inline and remote script. Please report any such case.

**Generated fonts.** Fonts contain only the outlines and metadata you supplied. Output is reproducible
(`--timestamp` / `SOURCE_DATE_EPOCH`), so you can verify a release artefact by rebuilding it.

**Out of scope:** attacks that require write access to your build output folder or toolchain; fonts you
produce being parsed by other software with its own bugs (we validate output structurally, but cannot
vouch for third-party renderers); and malicious folders that merely contain a huge number of legitimate
files.

## Supply chain

* `Cargo.lock` is committed and CI builds with `--locked`.
* `cargo deny` (advisories, licenses, bans, sources; see `deny.toml`) runs on every pull request for
  both the CLI workspace and the desktop app, and Dependabot proposes weekly updates for Cargo packages
  and GitHub Actions.
* Releases are built by the GitHub Actions workflow from a tag, with SHA-256 checksums attached
  (`SHA256SUMS.txt`). When signing secrets are configured, macOS builds are signed and notarised
  and Windows builds signed; unsigned builds are labelled as such in the release notes. See
  [RELEASING.md](RELEASING.md).
* Please verify the checksum of any download:
  `shasum -a 256 -c SHA256SUMS.txt` (macOS/Linux) or `Get-FileHash` (Windows).
