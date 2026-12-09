# Prompt 7: read the build output and fix problems

Paste the output of a build, a screenshot of the specimen page, or the list of diagnostics from the desktop app, and
ask the assistant to explain it and tell you what to change. Attach
[docs/TROUBLESHOOTING.md](../docs/TROUBLESHOOTING.md) and [docs/GLYPH-NAMING.md](../docs/GLYPH-NAMING.md); they define every message code.

````text
Here is the output of a MyFonty build (attached or pasted below). Use only the attached documentation to explain the
codes (MFnnn). Do not invent codes or options.

[PASTE THE BUILD OUTPUT, OR THE DIAGNOSTICS LIST]

1. Group the messages by cause and rank them: errors that stop the build, warnings that change the result, and
   informational notes that I can ignore. For each group say what it means in plain language and what to do, one action
   per line, with the exact command, setting or file rename.
2. For file naming problems (MF010 to MF014): give me the exact rename for each file, as a table Old name > New name, using
   the `U+XXXX.svg` form for letters.
3. For layout problems (spacing, baseline, size: MF030 to MF035, MF060 to MF064): tell me what MyFonty decided and why,
   whether it is probably wrong for my design, and the setting that overrides it.
4. For weight messages (MF070 to MF077): which glyphs were held at the base shape, why, and what to change (fix the glyph,
   change the declared weight, change the synthesis strength).
5. Which messages I can silence on purpose (`--allow CODE` or `ignore = [...]`) and which I should fix first.
6. If the output suggests a problem with the drawing (a glyph too small, a glyph on the wrong baseline, overlapping
   shapes), name the files to look at and what to look for.
7. Finish with the three most valuable changes, in order.
````

Common first fixes: rename mis-named files to `U+XXXX.svg`; make the artboard height identical for every glyph; expand strokes
and delete hidden shapes in the vector editor; set the declared weight to match the drawing.
