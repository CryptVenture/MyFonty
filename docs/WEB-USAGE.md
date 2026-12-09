# Using the generated fonts on the web

A build with the default web options produces, next to the font files:

* `<name>.css` with a ready `@font-face` rule and a utility class,
* `<name>-specimen.html`, a single self-contained preview page,
* `myfonty.json`, the machine-readable manifest.

## Quick start

Copy the font files and the CSS into your site, keep them in the same folder (or set
`web.url_prefix`, see below) and link the stylesheet:

```html
<link rel="stylesheet" href="/fonts/MyFont-Regular.css">
<h1 class="myfont">Hello</h1>
```

The generated CSS looks like this (WOFF2 + WOFF + TTF built, `font_display = "swap"`):

```css
@font-face {
  font-family: "MyFont";
  font-style: normal;
  font-weight: 400;
  font-display: swap;
  src: url("MyFont-Regular.woff2") format("woff2"),
       url("MyFont-Regular.woff") format("woff"),
       url("MyFont-Regular.ttf") format("truetype");
}

.myfont {
  font-family: "MyFont", sans-serif;
  font-style: normal;
  font-weight: 400;
}
```

The class name is the lower-case family name with non-alphanumeric characters turned into
hyphens (`My Font` becomes `.my-font`). The `sans-serif` fallback is only a default: change it
(`serif`, `monospace`, `cursive`) to match your design.

## What each format is for

| Format | Browsers | Use |
|---|---|---|
| WOFF2 | all current browsers (Chrome 36+, Firefox 39+, Safari 10+, Edge 14+) | primary; smallest |
| WOFF | IE 9+ and everything older than the WOFF2 versions | fallback for old browsers |
| TTF / OTF | anything that supports `@font-face` (IE 9+ for TTF) | last-resort fallback, desktop install |
| EOT | IE 6-8 and IE 9+ compatibility modes | only if you still support them |
| SVG | iOS Safari < 5, old Android browsers, Opera Mini | deprecated, opt-in |

For a modern site, `formats = ["ttf", "woff2"]` (plus `woff` if you want a safety net) is
enough. Order in `src` matters: the browser downloads the first entry whose `format()` it
understands, so MyFonty always lists the smallest format first.

## Why the `src` list looks like it does

When EOT is built the rule becomes:

```css
@font-face {
  font-family: "MyFont";
  /* ... */
  src: url("MyFont-Regular.eot");
  src: url("MyFont-Regular.eot?#iefix") format("embedded-opentype"),
       url("MyFont-Regular.woff2") format("woff2"),
       url("MyFont-Regular.woff") format("woff"),
       url("MyFont-Regular.ttf") format("truetype"),
       url("MyFont-Regular.svg#MyFont-Regular") format("svg");
}
```

* The first, plain `src` line is for IE 9 in compatibility mode, which cannot parse a source
  list.
* IE 6-8 read `?#iefix` as part of the single URL they understand and ignore the rest;
  every other browser skips the unknown `embedded-opentype` hint and moves on.
* The SVG source is last; its fragment (`#MyFont-Regular`) is the `id` of the `<font>`
  element inside the file.

## CSS options (`[web]` in `myfonty.toml`)

| Key | Effect |
|---|---|
| `css = true` | write `<name>.css` |
| `specimen = true` | write `<name>-specimen.html` |
| `font_display` | `swap` (default), `block`, `fallback`, `optional`, `auto`; see below |
| `url_prefix` | prepended verbatim to every font URL, e.g. `"/fonts/"` or `"https://cdn.example.com/f/"` (include the trailing slash) |
| `unicode_range = true` | emits `unicode-range:` with every encoded code point |

**`font_display`:** `swap` shows fallback text immediately and swaps when the font arrives
(best default for text). `optional` never swaps late, which avoids layout shift for
decorative fonts. `block` hides text for up to ~3 s (icon fonts).

**`unicode-range`:** the browser only downloads the file if the page uses one of the listed
characters. That is a good fit when you ship one font per script/subset; for a single font
leave it off, or the page will use the fallback font for characters outside the range.

## Weights, styles and families

Each build describes exactly one style (`style.weight`, `style.italic`, `style.width`).
Build the other styles as separate runs with the same `names.family` and different
weight/italic settings, then include all the generated stylesheets: the browser matches
`font-weight` / `font-style` / `font-stretch` to the right file. `font-stretch` is only written
when the width class is not 5 (normal).

## Kerning

Fonts with kerning pairs ship them as `GPOS` `kern` (all browsers apply it by default for text, and
`font-kerning: auto|normal` keeps it on; `font-kerning: none` or `font-feature-settings: "kern" 0`
turns it off). WOFF and WOFF2 carry the table unchanged. The legacy `kern` table is added to the
TTF/EOT files for old GDI-based software (up to 10,920 pairs); the SVG font gets `<hkern>`
elements. The specimen's tester sets `font-kerning: normal; font-feature-settings: "kern"`, and the
manifest lists `kerning.pairs`.

## Ligatures and alternates

Ligature glyphs (`f_i.svg` and friends) are available automatically through the standard
`liga` feature. Stylistic alternates are activated with `font-feature-settings`:

```css
.fancy { font-feature-settings: "ss01" 1; }
```

The specimen page shows ligatures and alternates in their own sections.

## Serving

* Serve fonts with the right MIME types: `font/woff2`, `font/woff`, `font/ttf`,
  `font/otf`, `application/vnd.ms-fontobject` (EOT), `image/svg+xml`.
* Cross-origin fonts (CDN, another domain) need `Access-Control-Allow-Origin` on the font
  responses; browsers refuse to use them otherwise.
* Fonts are static: use long cache lifetimes with fingerprinted file names, e.g.
  `Cache-Control: public, max-age=31536000, immutable`.
* Preload the one file every visitor needs to avoid a late swap:

  ```html
  <link rel="preload" href="/fonts/MyFont-Regular.woff2" as="font" type="font/woff2" crossorigin>
  ```

  (`crossorigin` is required for font preloads even on the same origin.)

## The specimen page

`<name>-specimen.html` has no external requests and works from `file://`: the best font is
embedded as a base64 `data:` URI (WOFF2 preferred), CSS and JavaScript are inline. It has a
glyph grid (every encoded glyph with code points and name; click one for details), a live
type tester with a size slider, the metrics, licence/designer information and the CSS
snippet. It follows the system light/dark preference and has a theme toggle. Fonts above 6 MiB
are referenced by their relative file name instead of embedded; in that case keep the page
next to the font file.

## The manifest

`myfonty.json` lists the tool version, family/style/version, metrics, every glyph (name,
code points, advance, ligature components) and every produced file with size and, when the
build records it, a SHA-256 hash. Use the hashes for cache-busting or integrity checks:

```html
<link rel="preload" href="/fonts/MyFont-Regular.woff2" as="font" type="font/woff2" crossorigin
      integrity="sha256-...">
```

(`integrity` expects base64, the manifest stores lower-case hex.)

## Licensing

The manifest and specimen repeat the copyright, licence and designer strings from
`[names]`. Make sure the licence you set allows web embedding; EOT files carry the OS/2
`fsType` of the font (MyFonty writes 0, "installable embedding").
