# Prompt 0: from an idea to a design brief (and the style block for the contact sheet)

Use this first when you only have a vague idea ("a font for a coffee brand", "something like handwriting but tidy").
A chat model turns it into a precise typographic brief and, most usefully, writes the **STYLE block** that
[prompt 1](01-contact-sheet.md) needs, so every sheet you generate describes the same typeface in the same words.

## The prompt

````text
You are a senior type designer helping me plan a new font that I will draw as a single AI-generated contact sheet,
trace to vectors and build with MyFonty (a tool that compiles one SVG per glyph into TTF/OTF/WOFF/WOFF2 files).

MY IDEA
[Describe it in your own words: what it is for, the mood, any fonts or things you like, what it must NOT look like.]

USE
[Headlines / body text / logo / UI / packaging / display only / all of the above. Languages: Latin only, or also ...]

ASK ME up to 5 short questions ONLY if the answers would change the design a lot. If I have not answered, make a
sensible choice and tell me what you chose.

THEN GIVE ME, in this order:
1. A one-paragraph design concept.
2. The design decisions, each in one line with the reason: classification (sans, serif, slab, script, display, mono ...);
   proportions (x-height as % of cap height, width: condensed / normal / extended); stroke model (monoline or contrast, how
   much); terminals; corners; joins and curves; stem weight as % of cap height for the Regular weight (typical text
   faces: 9 to 14%; bold: 16 to 22%); spacing character (tight / normal / loose); diacritics style; what makes it distinctive.
3. Hard constraints for readability: what must be clearly different from what (I l 1 |, O 0, rn m, cl d), and the
   minimum stroke thickness and smallest counters that stay open at small sizes.
4. The STYLE block for my contact-sheet prompt, written as exactly these five lines (concrete, visual, measurable,
   no marketing language, no references to existing font names or designers):
   - Description: ...
   - Weight: ...
   - Case and proportions: ...
   - Slant: ...
   - Details that must repeat on every glyph: ...
5. Three family names (check that they are not obviously an existing commercial font) and a one-line rationale for each.
6. Which weights and styles to draw by hand later (Light / Bold / Italic) and which to let the software synthesize
   (MyFonty can synthesize weights and a slanted italic; drawn masters give better results for the extremes).
Keep the answer under 600 words and end with the STYLE block so I can copy it.
````

Paste the five lines of the STYLE block into the `THE FONT'S STYLE` section of prompt 1. Keep them word for word for every
later sheet of the same family (other weights, italic, more glyphs).
