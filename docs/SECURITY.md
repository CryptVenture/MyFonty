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
  selected). Nothing outside it is opened because of SVG content. **Symlinks:** the folder scan follows
  a symlinked `.svg` file (or sub-folder, with `input.recursive`) to its target, so a link inside the
  input folder can make MyFonty read an SVG that lives elsewhere. Only files with an `.svg` extension
  that are regular files are read, loops are detected, and nesting is limited to 32 levels; the
  content is still subject to every limit below. Do not point MyFonty at a folder from an untrusted
  source if that folder may contain links to files you do not want read.
* The only files written are the build outputs inside the output folder, with names derived from the
  font family / `output.basename` after sanitising. `output.basename` is **rejected** (configuration
  error, exit 2) if it contains a path separator, `..` or control characters, so it cannot name a file
  outside `output.dir`. A build never overwrites an `.svg` file that lives in the input folder (for
  example `output.dir` equal to the input folder with the SVG-font format and a colliding name): it
  stops with a configuration error before writing anything. Files are written atomically (hidden
  temp file in the output folder, then rename), after every format was built in memory, so a failed
  build never leaves a half-written font and an existing symlink at an output name is replaced, not
  written through.
* **Resource limits** (`[input.limits]`, see [CONFIG.md](CONFIG.md#inputlimits)) bound what a hostile
  SVG can cost: file size (10 MiB, checked while reading, `MF025`), number of files (20 000, `MF026`),
  path segments per glyph including strokes (500 000), contours per glyph (5 000), element nesting
  (128) and elements after `<use>` / `url(#id)` expansion (200 000) (all `MF027`), and coordinate /
  viewBox magnitude (1e7, non-finite values refused, `MF028`). Billion-laughs style `<use>`
  fan-out is detected by a linear-time pre-scan before the SVG library expands it (the library only
  limits nesting depth), XML entity expansion is bounded by the XML parser, and very small dash
  patterns on long paths are refused before they are expanded. Each limit is tested with hostile
  fixtures that must fail fast. A rejected file is skipped with a warning naming it (`--strict` makes that fatal),
  exactly like an unparsable file; the other files are unaffected. The limits are settings: a project file
  you did not write can raise them, so review `[input.limits]` in projects from untrusted sources.
  Remaining caveat: the limits bound each file, not the total work of a folder with thousands of
  maximum-size files; and processing time is roughly proportional to the limits (a file at the
  contour limit can take a second or more).
* Config files use `deny_unknown_fields`; values are range-checked (units per em, weights, ...).

**No network access.** Neither the library, the CLI nor the desktop app opens a network connection.
There is no update check, no crash reporting and no analytics. (The desktop app is built on Tauri, whose
dependency tree contains HTTP client crates for its development-server tooling; MyFonty's own code does
not use them, the webview loads only bundled files, and the app's content security policy forbids remote
resources.) Generated CSS and specimen pages reference only the font files you produce.

**Memory safety.** The workspace is written in safe Rust, with one exception: the Windows font registration
(`crates/myfonty-core/src/install/windows.rs`, raw Win32 calls behind `cfg(windows)`, see [INSTALL.md](INSTALL.md)). Third-party
dependencies may use `unsafe` internally; they are limited to well-known, widely used crates and are
audited in CI (see below).

**Desktop app.** The webview runs with a strict CSP (`default-src 'self'`, no inline script, no remote
origins, no `eval`). The UI has no filesystem or shell permissions of its own: its capability set is
`core:event:allow-listen` / `allow-unlisten` for the main window only (a unit test pins this and the
CSP), and it calls a small, typed set of commands implemented in Rust, which in turn call
`myfonty-core`. Those commands do not trust the paths they are given: every path is canonicalised
(symlinks and `..` resolved) and checked against folders the Rust side learned about from trusted
events. `read_font_bytes` and `validate_font` only accept `.ttf` / `.otf` / `.woff` / `.woff2`
regular files of at most 64 MiB that really live inside the output folder of a build run in this
session or of an opened project; `reveal_in_file_manager` only accepts paths inside the open
project's input / output folders or a folder picked in the native dialog, and folders with an
extension (`Foo.app`) are revealed rather than opened so nothing can be launched; `save_config_file`
only writes a `.toml` / `.json` project file that was opened or chosen in the native save dialog;
`path_kind` ignores relative paths. This is defence in depth: a compromised webview could still ask
for a build or open a project of its choosing, but cannot read arbitrary files or overwrite arbitrary
paths through these commands. Text
shown in the UI that originates from files (file names, diagnostics) is escaped or set as text; even if a
case were missed, the CSP blocks inline and remote script. Please report any such case.

**Installing fonts (trust boundary).** `myfonty install` and the desktop **Install** button write outside the
output folder, so they are deliberately narrow. The destination is always computed by `myfonty-core` from the
platform (per-user folders only, never a system folder, never elevated); neither the desktop webview nor a
project file can supply it (only the CLI's explicit `--dest DIR`, which copies and registers nothing). The desktop
command takes no path at all: the fonts come from the build report of this session, whose output folder must be
a trusted output folder, like `read_font_bytes`; `overwrite` is a plain boolean. Only `.ttf` / `.otf` regular files
of at most 64 MiB are read (symbolic links, directories and other types are refused, never followed), each is
validated first and refused on errors, the bytes that were validated are the bytes written, and files are
replaced atomically (temp file + rename). An already installed copy is never replaced without confirmation.
Uninstall deletes only files named in MyFonty's own install record, and refuses a record whose paths are not
plain font file names inside the family's own folder, so a tampered record cannot delete other files. The record
lives in the per-user app-data folder, never in the shared font folder. After a successful install the desktop
app also lets "Show in Finder / File Explorer / Files" reveal the destination folder (taken from core's report,
never from the webview); on macOS that is `~/Library/Fonts`, so the webview can reveal or open that folder (never
files inside it as a launch).

**Generated fonts.** Fonts contain only the outlines and metadata you supplied. Output is reproducible
(`--timestamp` / `SOURCE_DATE_EPOCH`), so you can verify a release artefact by rebuilding it.

**Out of scope:** attacks that require write access to your build output folder or toolchain; fonts you
produce being parsed by other software with its own bugs (we validate output structurally, but cannot
vouch for third-party renderers); and malicious folders that merely contain a huge number of legitimate
files (up to the `max_files` limit; the total time is then proportional to the number of files).

### Project files are trusted configuration

A project file (`myfonty.toml` / `.json` / `.myfonty`) decides where a build writes
(`output.dir`) and which limits apply (`[input.limits]`). Treat one from an untrusted source like
a build script: review it before pressing Build. Concretely, a hostile project could point
`output.dir` at a folder you own and replace files there that have the same names as the
generated fonts (`<Family>-<Style>.ttf`, `.css`, ...). MyFonty never overwrites `.svg` inputs and
writes atomically, but it does not ask before writing into a folder named by the project.

The desktop app registers a build's output folder as readable (font extensions only, 64 MiB cap)
and revealable in the file manager after that build, including one named by an opened project.
It does not require the output folder to be picked in a native dialog first, because typing the
path is a supported workflow and the build writes there regardless. The webview itself loads
only bundled files under a strict CSP with no remote content, so the config it sends comes from
the user's own edits or from a project file they chose to open.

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

### Desktop: files a project may ask packaging to read

The licence file and extra files of `[package]` are read only if the user picked them in the native file dialog or they sit inside the folder of the opened project file. A project from someone else therefore cannot make the desktop app pack `~/.ssh/id_rsa` into the distribution zip. The CLI reads whatever the project file names, like any build file, so run it on projects you trust.
