# Distribution package

One zip file with everything needed to hand a font to other people: every built font and web file, the
licence, a README and checksums. It is written into the output folder after the build.

```bash
myfonty build ./svgs --package            # build, then zip
myfonty package ./dist                    # zip an existing build, no rebuild
myfonty licenses                          # the licences MyFonty knows
```

Desktop: Settings > Output formats > Distribution package, then Build. The Build view lists the zip
(with its size and a "Show in Finder / File Explorer" button) and has a **Package now** button that zips
the last build without building again.

## What is in the zip

Everything sits in one top-level folder `<name>/` (default `<Family>-<version>`, for example
`WebVentures-1.000/`), so unzipping never scatters files over the folder it is unzipped into.

```
WebVentures-1.000/
  fonts/        TTF and OTF: the files to install on a computer (also the variable *-VF.ttf and the
                static instance files of a multi-weight family)
  web/          WOFF, WOFF2, EOT, SVG font, the stylesheet, the specimen page, and a copy of every
                TTF/OTF the stylesheet links to. Upload this folder as it is.
  LICENSE.txt   the licence text (and OFL.txt, the same text under its customary name, for the OFL)
  README.txt    generated: styles, formats, how to install, how to use on the web, licence, version
  CHECKSUMS.sha256   SHA-256 of every other file; `sha256sum -c CHECKSUMS.sha256` inside the folder
  myfonty.json  the build manifest (its file names are those of the build folder, not of the zip)
  <extra files> anything listed in package.extra (FONTLOG.txt, credits ...)
```

**Why TTF/OTF appear twice.** The stylesheet lists TTF and OTF after WOFF2 and WOFF as fallbacks, and
the specimen may link to them. Keeping `web/` self-contained means every link in it works after you
upload only that folder; the cost is one extra copy of the desktop fonts (a few kilobytes for a font drawn
from SVGs). MyFonty parses the stylesheet and the specimen and copies exactly the TTF/OTF they link to;
if `web.css` is off, no copies are made. When `web.url_prefix` is set (for example `/fonts/`) the
packaged stylesheet has the prefix removed so its links work inside the zip (diagnostic `MF125`);
the stylesheet in the output folder is not changed.

With an italic companion ([ITALICS.md](ITALICS.md)) the italic fonts (`<Family>-Italic.ttf`, `<Family>-BoldItalic.ttf`,
`<Family>-Italic-VF.ttf`, ...) are in `fonts/` and `web/` like the upright ones, and the README lists the italic styles.

Not in the zip: the zip itself, temporary files, your input SVGs, and project files.

## Licence

`package.license` chooses the text of `LICENSE.txt`:

| value | text |
|---|---|
| `auto` (default) | follows `names.license` / `names.license_url` (see below) |
| `ofl` | SIL Open Font License 1.1. The first lines are your `names.copyright`, then the official text. |
| `apache2` | Apache License 2.0, unchanged |
| `mit` | MIT License with your `names.copyright` as its copyright line |
| `cc0` | CC0 1.0 Universal legal code, unchanged |
| `none` | no licence file (the README says so) |

`package.license_file` wins over all of these: the file is copied as `LICENSE.txt`. Relative paths are
resolved against the project file's folder, like `input.dir`, and saved back relative.

**Auto** recognises `names.license` / `names.license_url` against the licence catalog by whole words
(`OFL`, `Open Font License`, `SIL`, `Apache`, `MIT`, `CC0`, `Creative Commons Zero`, `CC BY`) and by the
usual URLs (`scripts.sil.org/OFL`, `openfontlicense.org`, `apache.org/licenses/LICENSE-2.0`,
`opensource.org/licenses/MIT`, `creativecommons.org/publicdomain/zero/1.0`). Other versions are not
mistaken for these (`Apache 1.1`, `CC BY-SA`), and a text naming two licences is not recognised. A
`names.license` of 200 characters or more that is not recognised is taken to be a licence text and written
verbatim; anything else gives no licence file and the warning `MF121`. CC BY 4.0 and "All rights reserved"
are recognised too: CC BY 4.0's full text is packaged (only through `auto`), and "All rights reserved"
writes a short file with your copyright line and your `names.license` (add your real agreement with
`package.extra` or `package.license_file`).

The licence catalog (`myfonty licenses`, `myfonty_core::license_options()`) is the one table behind
`auto`, the packaged texts and the desktop app's licence drop-down. Each entry carries the short texts
for the font's `name` table (IDs 13 and 14); choosing one in the desktop app fills `names.license` and
`names.license_url` with them (asking before it replaces text you wrote). `package.license` stays `auto`,
so the package follows the metadata. MyFonty never changes the name table on its own: if the package
uses a known licence while `names.license` or `names.license_url` is empty, `MF123` suggests filling them.

**Your responsibility.** MyFonty ships the standard texts and fills in the copyright line you give it. It
does not give legal advice: you choose the licence, you are the copyright holder, and `names.copyright`
must be true. If it is empty the licence file carries a clearly marked placeholder
(`Copyright (c) <dates>, <Copyright Holder> ...`) and `MF122` warns. A Reserved Font Name belongs in
`names.copyright` (`Copyright (c) 2026 Name, with Reserved Font Name "X".`); MyFonty adds none itself.

Sources of the shipped texts (kept unmodified in `crates/myfonty-core/src/licenses/`; the tests pin their
SHA-256 hashes):

| licence | source | SHA-256 |
|---|---|---|
| SIL OFL 1.1 | https://openfontlicense.org/documents/OFL.txt | `1d361a8f8e8ce6e68457dcd93fb56e162e6baa3bbb7e7573a290d44399f6b57e` |
| Apache 2.0 | https://www.apache.org/licenses/LICENSE-2.0.txt | `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30` |
| MIT | https://spdx.org/licenses/MIT.html (text of the SPDX licence list) | `b05785f9f18e6716bab63424b11454513b9943a222595b70411009202fc592b5` |
| CC0 1.0 | https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt | `a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499` |
| CC BY 4.0 | https://creativecommons.org/licenses/by/4.0/legalcode.txt | `9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411` |

## Reproducible

The same inputs give a byte-identical zip: entries are sorted, every entry has the same time (from
`output.timestamp`, else `SOURCE_DATE_EPOCH`, clamped to ZIP's 1980-2107 range; without either, 1980-01-01),
permissions are fixed (files 0644, folders 0755), there are no extra fields or comments, WOFF and WOFF2
are stored (they are already compressed) and everything else is deflated. The README shows the build date only
when a timestamp is set; MyFonty never writes "now". Zip times are UTC. The writer is a small module of
its own (`zipwriter.rs`, on top of `flate2`) instead of the `zip` crate, whose default build pulls in
encryption, bzip2, zstd, xz and random-number dependencies this does not need.

## Settings

```toml
[package]
enabled = true                 # write the zip after a successful build
name = "WebVentures-1.000"     # zip and folder name; default <family>-<version>
license = "auto"               # auto | ofl | apache2 | mit | cc0 | none
license_file = "LICENSE-my.txt"
readme = true
checksums = true
extra = ["FONTLOG.txt"]        # at most 20 files of at most 5 MiB, placed at the top
```

Flags: `--package` / `--no-package`, `--package-name NAME`, `--package-license auto|ofl|apache2|mit|cc0|none`
(`--license` is the font's `names.license`), `--package-license-file PATH`, `--package-extra PATH` (repeatable).
`name` must be a plain file name; `extra` and `license_file` must be regular files (a bad value is a
configuration error, exit 2, before anything is written). Extra files are named by their base name and may not
reuse a name the package writes itself. The zip is written atomically like every other output; a failed
packaging leaves the previous zip untouched.

`myfonty package [DIR|CONFIG]` reads the build's `myfonty.json`, checks every file against the SHA-256 the
build recorded (`MF124` if a file is missing or changed) and writes the zip: the way to add a licence or
README afterwards, or to re-package, without rebuilding. In the desktop app, files for `license_file` and
`extra` must be chosen with the file picker (or come from the project file); the app refuses to read other paths.

## Diagnostics

| code | severity | meaning |
|---|---|---|
| `MF120` | info | packaged: path, file count, size |
| `MF121` | warning | the package has no licence file |
| `MF122` | warning | `names.copyright` is empty; the licence file has a placeholder |
| `MF123` | info | known licence in the package, but `names.license` / `names.license_url` are empty |
| `MF124` | error | a file to package is missing, unreadable or changed since the build |
| `MF125` | info / warning | stylesheet links checked (and `url_prefix` removed); warning when a link points outside the package |

All go through `ignore` and `strict` like the other diagnostics.
