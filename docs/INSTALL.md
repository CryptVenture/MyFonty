# Installing the built fonts on this computer

After a build you can install the fonts for **the current user** with one action: the **Install on this
Mac / PC / computer** button in the desktop app's Build view, `myfonty install`, or `myfonty build --install`.
There is a matching **Uninstall** (`myfonty uninstall`). MyFonty never asks for administrator rights and never
touches the system font folders.

```sh
myfonty build ./glyphs -o dist -f ttf        # build, then
myfonty install dist                          # install what is in dist/ (or: myfonty install  inside the project)
myfonty build ./glyphs --install              # build and install in one go
myfonty uninstall dist                        # or: myfonty uninstall --family "My Family"
```

## What is installed

* Only **TTF and OTF** files from the build (never WOFF, WOFF2, EOT, SVG, CSS). Nothing else in the folder is read.
* **One file per style**: the TTF by default (`--format otf` installs the OTF instead; a style that only has an
  OTF falls back to it). TTF and OTF of the same style are never installed together: two entries for one font
  confuse every operating system.
* **Italic styles** ([ITALICS.md](ITALICS.md)) are styles of their own: `<Family>-Italic.ttf` and `<Family>-BoldItalic.ttf`
  are installed with the upright fonts (one file per style, the same rules), and `--variable` installs both
  `<Family>-VF.ttf` and `<Family>-Italic-VF.ttf`. Uninstalling removes them together.
* **Multi-weight families**: the **static instances** (`<Family>-Light.ttf`, ...) by default, because every app
  handles them, including Office and older software. `--variable` installs the variable font
  (`<Family>-VF.ttf`) **instead** (not in addition, to avoid duplicates). Switching between the two later
  asks for confirmation and removes the other set (see below).
* Every font is validated first (the same checks as `myfonty validate`). A font with errors is refused (`MF133`)
  and **nothing** is installed; warnings are shown. Fonts must be regular files of at most 64 MiB; symbolic
  links and non-files are refused, and files are read from memory exactly once, so what was checked is what is
  copied.

## Where files go (per user)

| System | Fonts are copied to | Made known to the system by |
|---|---|---|
| macOS | `~/Library/Fonts/` | nothing needed; new apps see them at once (Font Book lists them under *User*) |
| Linux | `$XDG_DATA_HOME/fonts/MyFonty/<Family>/` (default `~/.local/share/fonts/MyFonty/<Family>/`) | `fc-cache -f <that folder>` when `fc-cache` exists (a missing `fc-cache` is only a note, `MF132`) |
| Windows 10 1803+ | `%LOCALAPPDATA%\Microsoft\Windows\Fonts\` | registry value `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Fonts` named `<Full name> (TrueType)` (or `(OpenType)`) with the full file path as data, then `AddFontResourceW` and a `WM_FONTCHANGE` broadcast |

The destination is always computed by MyFonty from the platform. The desktop app cannot supply a path; the CLI
`--dest DIR` is the only override and it only **copies** (no `fc-cache`, no registry, no registration).

Registry value names are the font's real full name (name ID 4); two fonts that would get the same name get
` 2`, ` 3` ... so none overwrites another.

**Install record.** MyFonty remembers exactly what it installed in
`<app data>/MyFonty/installed/<Family>-<hash>.json` (macOS `~/Library/Application Support`, Linux
`$XDG_DATA_HOME`, Windows `%LOCALAPPDATA%`; with `--dest` it is the hidden file `.myfonty-installed-*.json` in that
folder). The record lists the file names, SHA-256, versions and registry names. **Uninstall removes only the
files in the record** (and the registry values), nothing else in `~/Library/Fonts` or the Windows font folder, and
it refuses a record whose paths do not match the family's own folder. Uninstalling something that was never
installed is a clear message, not an error.

## Already installed? You are asked first

`install` looks for an existing install of the same files (same names in the destination, or a record for the
same family). Nothing is overwritten silently:

* **Identical** (byte for byte): reported as *already installed and up to date* (`MF137`), nothing is asked or written.
* **Different**: the copy is not touched. The message shows the installed and the new version
  (`installed version 1.000, new version 1.010`). Desktop: a dialog *Replace installed copy / Cancel*.
  CLI in a terminal: `Replace the installed copy? [y/N]`. CLI without a terminal or with `--json`: nothing is
  replaced, the message is printed and the exit code is **1** (`MF138`) unless you pass `--yes` / `-y`.
  `--dest` follows the same rules for files already in that folder.
* **Replace** (confirmed, `MF131`): files are first written as hidden temp files in the destination folder and
  then renamed into place, so a failure leaves the old files intact and no temp files behind. Files of an earlier
  install of this family that are not part of the new set (for example the TTFs when you now install the OTFs) are
  removed. Re-installing is idempotent.

## Command line

```
myfonty install [DIR|CONFIG|FONT...] [-f|--format ttf|otf] [--variable] [-y|--yes] [--dest DIR] [--json]
myfonty uninstall [DIR|CONFIG] [--family NAME]... [--dest DIR] [--json]
myfonty build ... --install [--install-format ttf|otf] [--install-variable] [--yes]
```

`DIR` is a folder of built fonts, or a project folder / project file (its `output.dir` is used); with no
argument the project in the working folder is used; font files can be given directly. `build --install`
installs only after a successful, validated build and exits 1 when the install fails. With `build --json
--install` stdout carries two JSON documents: the build report, then the install result. `-q` hides the
summaries; errors and the exit code stay. Usage errors exit 2, refusals and install failures exit 1, I/O errors 3.

JSON of `install`: `{"status": "installed"|"up-to-date"|"already-installed", ...}` with `files[]` (path,
version, replaced, unchanged, `registry_value` on Windows), `destination`, `hint`, `diagnostics[]`; for
`already-installed`: `family`, `destination`, `files[]` (`same_content`, `installed_version`, `new_version`,
`stale`) and `summary`.

## Diagnostics

| Code | Severity | Meaning |
|---|---|---|
| MF130 | info | installed N font file(s) to the folder |
| MF131 | info | replaced existing installed files (confirmed) |
| MF132 | info | `fc-cache` missing or failed: the font may need a log-out or an app restart |
| MF133 | error | refused: the font failed validation / is not a regular readable font file |
| MF134 | error | cannot write, replace or remove (permission denied / font in use), with the OS reason |
| MF135 | info | uninstalled (or: not installed, nothing to remove) |
| MF136 | error | nothing to install (no TTF/OTF in the build, requested format or variable font missing) |
| MF137 | info | already installed and up to date |
| MF138 | warning | already installed; not replaced (no confirmation) |

They honour `ignore` like every other code (infos and warnings only).

## Removing fonts by hand

* macOS: delete the files from `~/Library/Fonts` (Finder: *Go > Go to Folder*).
* Linux: delete `~/.local/share/fonts/MyFonty/<Family>/` and run `fc-cache -f`.
* Windows: *Settings > Personalization > Fonts*, select the family and *Uninstall*; or delete the files in
  `%LOCALAPPDATA%\Microsoft\Windows\Fonts` and the matching values under the registry key above.
* Optionally delete the record file in the app-data folder.

## Troubleshooting

* **The font does not show up in an app**: apps read the font list when they start. Restart the app (some need a
  log-out). Adobe, Office and browsers keep their own font caches; restarting is usually enough.
* **macOS Font Book** validates fonts when you add them itself; fonts copied to `~/Library/Fonts` are not
  validated by Font Book, but MyFonty validates them first. If macOS shows a font as disabled, open Font Book and
  *Validate Font*.
* **Windows "font in use" / access denied** (`MF134`): a running program holds the installed file. Close apps that
  use the font or sign out and in, then install again. A font that was installed through the registry can also be
  removed under *Settings > Fonts*.
* **Linux**: if `fc-cache` is missing, install `fontconfig`; fonts also appear after a log-out.
* **Installed two copies**: the same family installed by other means (for example double-click in Font Book)
  appears twice; remove one.
* **Windows before 10 1803**, or a locked-down PC where per-user fonts are disabled, cannot install without
  administrator rights; use `--dest` and install manually.

## Notes on the Windows layer

The Windows registration is the only OS-specific code (`crates/myfonty-core/src/install/windows.rs`, using
`windows-sys` behind `cfg(windows)`) and the only place in the workspace with `unsafe` (raw Win32 calls). All
decisions (file names, registry value names, which fonts) are made by portable code behind the `Platform` trait
and are unit-tested with a fake platform on any host; the Win32 calls themselves are only type-checked from other
systems (`cargo check --target x86_64-pc-windows-msvc`) and should be exercised on a real Windows machine.
