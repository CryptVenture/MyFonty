# Prompt 3: build with MyFonty (project setup and settings)

Use this when you have an export folder of SVGs (from [prompt 2](02-illustrator-trace-and-export.md) or from anywhere
else) and want an LLM to set up the build for you: the command, or a complete `myfonty.toml`, with sensible names,
weights and metadata. Give the assistant the MyFonty documentation so it does not invent options: attach
[docs/CONFIG.md](../docs/CONFIG.md), [docs/CLI.md](../docs/CLI.md) and [docs/USAGE.md](../docs/USAGE.md).

## The prompt

````text
You are helping me build a font with MyFonty. Use ONLY the attached MyFonty documentation (CONFIG.md, CLI.md, USAGE.md)
for option names and values. If something I ask for is not in the documentation, say so instead of inventing an option.

MY PROJECT
- Folder of SVG glyphs: [PATH]. Files are named U+XXXX.svg (for example U+0041.svg). The artboards are 1000 units tall, the
  baseline is 800 from the top, widths equal the ink.
- Font family name: [NAME]. Style it ends up as: [Regular / Bold / Light ...]. Declared weight: [100 to 900, see below].
- What it is for: [web / print / app / logo].
- Languages and glyphs: [Latin + Western European accents / ...]
- Weights I want: [just this one / a full family Light to Black, made automatically / these weights: ...].
- Italic: [no / yes, synthesized / yes, I drew it].
- Output: [all formats / only WOFF2 and TTF / ...], into [FOLDER]. Distribution zip: [yes/no]. Install the font on this
  computer after building: [yes/no].
- Author / copyright holder: [NAME]. Licence: [SIL Open Font License / Apache 2.0 / MIT / CC0 / proprietary / none yet].
  Website: [URL]. Vendor ID (4 letters): [e.g. ABCD, or "none"].

DECLARED WEIGHT. The base weight must match how heavy the drawing really looks, because synthesized weights are built
around it. Guide: thin hairline strokes 100 to 200; light 300; normal text 400; slightly bolder 500; semibold 600;
bold 700 (stems around 15 to 18% of the cap height); extra bold 800; black 900 (stems 20% or more). If you cannot judge,
ask me. A declared weight that is too light for the drawing shows up as extreme Bold and Black weights when weights are synthesized.

GIVE ME
1. The exact command (`myfonty build ...`) with every flag explained in one line each.
2. A complete `myfonty.toml` for the same settings, ready to save next to the SVGs, with a comment on each non-default
   line. Use only keys that exist in CONFIG.md.
3. The expected output files and where they appear.
4. What to check after the build (the messages to read, the first things to look at in the specimen page), and the three
   warnings most likely for this kind of project, with what each means.
5. Anything in my answers that looks wrong or inconsistent, as a short list at the end.
````

## Handy facts

* `myfonty build ./export --family "My Font" --weight 400` is a complete minimal build. `--auto-weights` adds Light to
  Black automatically, `--package` adds the distribution zip, `--install` installs the result for the current user.
* The same settings are the desktop app's Settings pages; "Save Project" writes `myfonty.toml` next to the SVGs.
* A build never changes your SVGs.
