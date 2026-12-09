# Prompt 6: names, metadata and licence

MyFonty warns (`MF050` to `MF053`) when a font has no family name, copyright, licence or vendor ID, and it writes them
into the font's name table, the specimen page and the distribution zip. This prompt gets all of it right once.

````text
Help me fill in the metadata for a font I made. Ask me for anything missing instead of inventing it (never invent a
copyright holder, a website or a registered trademark).

DETAILS
- Family name: [...]  Designer / copyright holder: [...]  Year first published: [...]
- Website or contact URL: [...]  Where the font will be distributed: [my website / GitHub / a foundry / client only]
- Intended licence: [open source (OFL) / permissive (Apache 2.0, MIT) / public domain (CC0) / attribution (CC BY) /
  proprietary / undecided]. If undecided, ask me three plain questions and recommend one.
- Weights and styles in the family: [...]

GIVE ME
1. The exact copyright line ("Copyright (c) [year] [holder] (url)"), a short licence description line, and the licence URL,
   written for the font's name table.
2. The unique font identifier, the full name, the PostScript name and the typographic family/subfamily for each style, in
   the standard naming scheme (check the 63-character PostScript-name limit and the allowed characters; no spaces).
3. A 4-letter vendor ID suggestion (uppercase letters, not already used by a well-known foundry as far as you know,
   or "NONE" if I do not want one).
4. A 2-sentence description and a version string in the form 1.000.
5. The same information as a `[names]` section for myfonty.toml (use the key names from the attached CONFIG.md) and the
   matching `[package]` licence choice.
6. If the licence is the SIL Open Font License and I want a Reserved Font Name: where it goes in the copyright line.
7. Plain-language caveats (a short list): what the licence lets other people do, and what I must still add.
This is practical help, not legal advice; recommend a lawyer for anything commercial that matters.
````

Set the values in the desktop app (Settings > Names and the licence drop-down in the Build view) or in `myfonty.toml`.
The licence drop-down fills the licence text and URL and packs the licence file in the distribution zip.
