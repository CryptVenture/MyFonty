//! Self-contained HTML specimen page: glyph grid, live text tester, metrics, licence info.
//!
//! The page makes no network requests. The best available font file (WOFF2, then WOFF, TTF,
//! OTF) is inlined as a base64 `data:` URI; if the file cannot be read it is referenced by its
//! relative file name instead. Every string that originates from the font or config is escaped.

use std::fmt::Write;
use std::path::Path;

use myfonty_model::*;

use crate::css::{css, unicode_range};
use crate::escape::{base64, css_string, html, url_path};
use crate::weights::{Groups, fmt_weight, weight_range, weight_summaries};

/// Fonts are embedded in this preference order.
const EMBED_ORDER: [Format; 4] = [Format::Woff2, Format::Woff, Format::Ttf, Format::Otf];
/// Larger fonts are linked rather than inlined to keep the page loadable.
const MAX_EMBED_BYTES: u64 = 6 * 1024 * 1024;

const SAMPLE: &str = "The quick brown fox jumps over the lazy dog 0123456789";

/// The upright files and the files of the italic companion (`Artifact::italic`).
fn split(artifacts: &[Artifact]) -> (Vec<Artifact>, Vec<Artifact>) {
    let (italic, upright): (Vec<&Artifact>, Vec<&Artifact>) = artifacts.iter().partition(|a| a.italic);
    (upright.into_iter().cloned().collect(), italic.into_iter().cloned().collect())
}

/// Generate the specimen page. The font file chosen for embedding is read from
/// `cfg.output.dir` (where the build has already written it); see [`specimen_with_font`] and
/// [`specimen_embedded`] for the I/O-free variants.
pub fn specimen(font: &Font, cfg: &Config, artifacts: &[Artifact]) -> Result<String> {
    let (upright, italic) = split(artifacts);
    let read = |a: &Artifact| std::fs::read(Path::new(&cfg.output.dir).join(&a.file_name)).ok();
    if !Groups::of(&upright).is_plain() || !Groups::of(&italic).is_plain() {
        let files: Vec<(String, Vec<u8>)> = artifacts
            .iter()
            .filter(|a| a.format.is_some() && a.size <= MAX_EMBED_BYTES)
            .filter_map(|a| Some((a.file_name.clone(), read(a)?)))
            .collect();
        let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        return specimen_embedded(font, cfg, artifacts, &refs);
    }
    let best = |arts: &[Artifact]| {
        EMBED_ORDER.iter().find_map(|&f| {
            let a = arts.iter().find(|a| a.format == Some(f) && a.size <= MAX_EMBED_BYTES)?;
            Some((f, read(a)?))
        })
    };
    let (embedded, italic_embedded) = (best(&upright), best(&italic));
    let italic_rule = font_face_rule(&italic, italic_embedded.as_ref().map(|(f, b)| (*f, b.as_slice())), true);
    page(font, cfg, artifacts, Faces::Single(embedded.as_ref().map(|(f, b)| (*f, b.as_slice())), &upright), italic_rule)
}

/// Like [`specimen`] for a multi-weight family (artifacts carrying `instance` / `variable`), with
/// the bytes of the font files supplied by the caller as `(artifact file name, bytes)`. The variable
/// font (or, without one, each static instance) is inlined as a `data:` URI when its bytes are given
/// and the page stays below the embedding budget; otherwise it is referenced by relative URL.
/// A single-style build behaves like [`specimen_with_font`] with the best listed file. The italic
/// companion (`Artifact::italic`) is added the same way and switched on by an "Italic" checkbox.
pub fn specimen_embedded(font: &Font, cfg: &Config, artifacts: &[Artifact], files: &[(&str, &[u8])]) -> Result<String> {
    let (upright, italic) = split(artifacts);
    let find = |arts: &[Artifact]| {
        EMBED_ORDER.iter().find_map(|&f| {
            let a = arts.iter().find(|a| a.format == Some(f))?;
            let bytes = files.iter().find(|(n, _)| *n == a.file_name)?.1;
            Some((f, bytes))
        })
    };
    if Groups::of(&upright).is_plain() && Groups::of(&italic).is_plain() {
        let italic_rule = font_face_rule(&italic, find(&italic), true);
        return page(font, cfg, artifacts, Faces::Single(find(&upright), &upright), italic_rule);
    }
    let mut budget = MAX_EMBED_BYTES as usize;
    let mut rules = multi_faces(font, &upright, files, false, &mut budget);
    let italic_rules = multi_faces(font, &italic, files, true, &mut budget);
    // A plain upright half next to a weighted italic half (or the reverse) still needs its face.
    if Groups::of(&upright).is_plain() {
        rules.push_str(&font_face_rule(&upright, find(&upright), false));
    }
    page(font, cfg, artifacts, Faces::Multi(rules), italic_rules)
}

/// Like [`specimen`], with the font bytes to embed supplied by the caller (`None` = reference the
/// best artifact by relative URL).
pub fn specimen_with_font(
    font: &Font,
    cfg: &Config,
    artifacts: &[Artifact],
    embed: Option<(Format, &[u8])>,
) -> Result<String> {
    let (upright, italic) = split(artifacts);
    let italic_rule = font_face_rule(&italic, None, true);
    page(font, cfg, artifacts, Faces::Single(embed, &upright), italic_rule)
}

/// How the page's `mf-specimen` font is supplied.
enum Faces<'a> {
    /// One face (`embed` = inline bytes of the best artifact, `None` = relative URL) from the
    /// upright artifacts.
    Single(Option<(Format, &'a [u8])>, &'a [Artifact]),
    /// Multi-weight family: the ready-to-use `@font-face` rules.
    Multi(String),
}

/// `@font-face` rules of one half of a multi-weight specimen: one range face for the variable font,
/// otherwise one face per static instance. `files` supplies bytes to inline (within one shared size
/// budget). Empty when `artifacts` has no multi-weight files.
fn multi_faces(
    font: &Font,
    artifacts: &[Artifact],
    files: &[(&str, &[u8])],
    italic: bool,
    budget: &mut usize,
) -> String {
    let groups = Groups::of(artifacts);
    let style = if italic { "italic" } else { "normal" };
    let mut pick = |arts: &[&Artifact]| -> Option<String> {
        let a = EMBED_ORDER.iter().find_map(|&f| arts.iter().find(|a| a.format == Some(f)).copied())?;
        let fmt = a.format?;
        let bytes = files.iter().find(|(n, _)| *n == a.file_name).map(|(_, b)| *b).filter(|b| b.len() <= *budget);
        Some(match bytes {
            Some(b) => {
                *budget -= b.len();
                format!("url(\"data:{};base64,{}\") format(\"{}\")", fmt.mime(), base64(b), fmt.css_format())
            }
            None => format!("url(\"{}\") format(\"{}\")", css_string(&url_path(&a.file_name)), fmt.css_format()),
        })
    };
    let mut o = String::new();
    if !groups.variable.is_empty() {
        let weight = weight_range(font)
            .map_or_else(|| "normal".to_string(), |(lo, hi)| format!("{} {}", fmt_weight(lo), fmt_weight(hi)));
        if let Some(src) = pick(&groups.variable) {
            let _ = writeln!(
                o,
                "@font-face{{font-family:\"mf-specimen\";src:{src};font-weight:{weight};font-style:{style};font-display:block}}"
            );
        }
    } else {
        for (_, weight, arts) in &groups.instances {
            if let Some(src) = pick(arts) {
                let _ = writeln!(
                    o,
                    "@font-face{{font-family:\"mf-specimen\";src:{src};font-weight:{weight};font-style:{style};font-display:block}}"
                );
            }
        }
    }
    o
}

fn page(font: &Font, cfg: &Config, artifacts: &[Artifact], faces: Faces<'_>, italic_rules: String) -> Result<String> {
    let embed = match &faces {
        Faces::Single(e, _) => *e,
        Faces::Multi(_) => None,
    };
    let has_italic = !italic_rules.is_empty();
    let weights = weight_summaries(font);
    let multi = matches!(faces, Faces::Multi(_));
    let family = html(&font.names.family);
    let style = if multi { "Variable".to_string() } else { font.subfamily() };
    let mut o = String::with_capacity(32 * 1024 + embed.map_or(0, |e| e.1.len() * 4 / 3));

    o.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    o.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    o.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    if multi {
        let _ = writeln!(o, "<title>{family} \u{2013} type specimen</title>");
    } else {
        let _ = writeln!(o, "<title>{family} {} \u{2013} type specimen</title>", html(&style));
    }
    o.push_str("<style>\n");
    match &faces {
        Faces::Single(e, upright) => o.push_str(&font_face_rule(upright, *e, false)),
        Faces::Multi(rules) => o.push_str(rules),
    }
    o.push_str(&italic_rules);
    o.push_str(&STYLE.replace("/*DARK*/", DARK_VARS));
    if multi {
        o.push_str(WEIGHT_STYLE);
    }
    if has_italic {
        o.push_str(ITALIC_STYLE);
    }
    o.push_str("</style>\n</head>\n<body>\n");

    // Header
    o.push_str("<a class=\"skip\" href=\"#glyphs\">Skip to glyph grid</a>\n<header class=\"top\">\n<div>\n");
    let _ = writeln!(o, "<h1 class=\"family\">{family}</h1>");
    if multi {
        let list: Vec<String> = weights.iter().map(|w| format!("{} {}", html(&w.name), w.weight)).collect();
        let _ =
            writeln!(o, "<p class=\"sub\">{} \u{b7} version {}</p>", list.join(" \u{b7} "), html(&font.names.version));
    } else {
        let _ = writeln!(o, "<p class=\"sub\">{} \u{b7} version {}</p>", html(&style), html(&font.names.version));
    }
    o.push_str("</div>\n<button type=\"button\" id=\"theme\" class=\"btn\">Theme: auto</button>\n</header>\n<main>\n");
    let any_face = match &faces {
        Faces::Single(_, upright) => {
            embed.is_some() || upright.iter().any(|a| a.format.is_some_and(|f| EMBED_ORDER.contains(&f)))
        }
        Faces::Multi(rules) => !rules.is_empty(),
    };
    if !any_face {
        o.push_str("<p class=\"notice\" role=\"status\">No web font file was produced for this build, so glyphs are shown in a fallback font.</p>\n");
    }

    let (upright, _) = split(artifacts);
    tester(
        &mut o,
        font,
        multi.then(|| WeightUi { variable: !Groups::of(&upright).variable.is_empty(), weights: &weights }),
        has_italic,
    );
    metrics(&mut o, font);
    glyph_grid(&mut o, font);
    ligatures_and_alternates(&mut o, font);
    about(&mut o, font);
    usage(&mut o, font, cfg, artifacts);

    o.push_str("</main>\n<footer class=\"foot\"><p>Generated by MyFonty.</p></footer>\n");
    o.push_str("<script>\n");
    let mut script = SCRIPT.to_string();
    if multi {
        script = script.replace("})();\n", &format!("{WEIGHT_SCRIPT}}})();\n"));
    }
    if has_italic {
        script = script.replace("})();\n", &format!("{ITALIC_SCRIPT}}})();\n"));
    }
    o.push_str(&script);
    o.push_str("</script>\n</body>\n</html>\n");
    Ok(o)
}

/// The single `mf-specimen` face of a one-weight family from the best of `artifacts` (empty when there
/// is none). `italic` marks the italic companion's face.
fn font_face_rule(artifacts: &[Artifact], embed: Option<(Format, &[u8])>, italic: bool) -> String {
    let src = match embed {
        Some((fmt, bytes)) => {
            Some(format!("url(\"data:{};base64,{}\") format(\"{}\")", fmt.mime(), base64(bytes), fmt.css_format()))
        }
        None => EMBED_ORDER.iter().find_map(|&f| artifacts.iter().find(|a| a.format == Some(f))).map(|a| {
            format!(
                "url(\"{}\") format(\"{}\")",
                css_string(&url_path(&a.file_name)),
                a.format.map_or("", Format::css_format)
            )
        }),
    };
    let style = if italic { "italic" } else { "normal" };
    match src {
        Some(src) => format!(
            "@font-face{{font-family:\"mf-specimen\";src:{src};font-weight:normal;font-style:{style};font-display:block}}\n"
        ),
        None => String::new(),
    }
}

/// Sample string made only of characters the font can draw.
fn sample_text(font: &Font) -> String {
    let has: std::collections::BTreeSet<char> = font.cmap().into_iter().map(|(c, _)| c).collect();
    let pangram: String = SAMPLE.chars().filter(|c| has.contains(c) || *c == ' ').collect();
    let drawable = pangram.chars().filter(|c| !c.is_whitespace()).count();
    if drawable >= 8 {
        return pangram.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let fallback: String = has.iter().copied().filter(|c| printable(*c)).take(48).collect();
    fallback
}

/// Whether a code point should be drawn as itself in the grid.
fn printable(c: char) -> bool {
    !(c.is_control()
        || c.is_whitespace()
        || matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202F}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FE00}'..='\u{FE0F}'))
}

fn is_combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// Text to draw for a code point sequence (combining marks get a dotted-circle base).
fn display(chars: &[char]) -> Option<String> {
    if !chars.iter().all(|c| printable(*c)) {
        return None;
    }
    let mut s = String::new();
    if chars.first().is_some_and(|c| is_combining(*c)) {
        s.push('\u{25CC}');
    }
    s.extend(chars);
    Some(s)
}

fn cp_label(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// What the type tester needs to offer weight choices.
struct WeightUi<'a> {
    /// A variable font is on the page: a slider can reach any weight, not only the instances.
    variable: bool,
    weights: &'a [crate::WeightSummary],
}

fn tester(o: &mut String, font: &Font, weights: Option<WeightUi<'_>>, italic: bool) {
    o.push_str("<section aria-labelledby=\"tester-h\" class=\"card\">\n<h2 id=\"tester-h\">Type tester</h2>\n");
    o.push_str("<div class=\"controls\"><label for=\"size\">Size</label><input type=\"range\" id=\"size\" min=\"8\" max=\"240\" value=\"64\"><output id=\"size-out\" for=\"size\">64 px</output></div>\n");
    if let Some(w) = &weights {
        let (lo, hi) = weight_range(font).unwrap_or((400.0, 400.0));
        let default = w.weights.iter().find(|x| x.weight == font.style.weight).map_or(font.style.weight, |x| x.weight);
        if w.variable {
            let _ = writeln!(
                o,
                "<div class=\"controls\"><label for=\"weight\">Weight</label><input type=\"range\" id=\"weight\" min=\"{}\" max=\"{}\" step=\"1\" value=\"{default}\" data-variable=\"1\"><output id=\"weight-out\" for=\"weight\">{default}</output></div>",
                fmt_weight(lo),
                fmt_weight(hi),
            );
        }
        o.push_str("<div class=\"controls insts\" role=\"group\" aria-label=\"Named weights\">");
        for x in w.weights {
            let _ = write!(
                o,
                "<button type=\"button\" class=\"btn inst\" data-weight=\"{}\">{} <span class=\"count\">{}</span></button>",
                x.weight,
                html(&x.name),
                x.weight
            );
        }
        o.push_str("</div>\n");
    }
    if italic {
        o.push_str("<div class=\"controls\"><label><input type=\"checkbox\" id=\"italic\"> Italic</label></div>\n");
    }
    o.push_str("<label for=\"tester\" class=\"sr\">Editable sample text</label>\n");
    let _ = writeln!(
        o,
        "<textarea id=\"tester\" class=\"tester\" rows=\"3\" spellcheck=\"false\" style=\"font-size:64px\">{}</textarea>",
        html(&sample_text(font))
    );
    if weights.as_ref().is_some_and(|w| w.variable) {
        o.push_str("<p class=\"hint\">Edit the text above to preview it in this font. Drag the weight slider or pick a named weight: the page uses one variable font, so every weight in between is available.</p>\n</section>\n");
    } else if weights.is_some() {
        o.push_str("<p class=\"hint\">Edit the text above to preview it in this font. Pick a named weight: each one is its own static font file.</p>\n</section>\n");
    } else {
        o.push_str("<p class=\"hint\">Edit the text above to preview it in this font. Weight is fixed: this specimen shows a single style.</p>\n</section>\n");
    }
}

fn metrics(o: &mut String, font: &Font) {
    let m = &font.metrics;
    let encoded = font.cmap().len();
    let ligatures = font.glyphs.iter().filter(|g| g.ligature.is_some()).count();
    let alternates = font.glyphs.iter().filter(|g| g.alternate_of.is_some()).count();
    let rows: Vec<(&str, String)> = vec![
        ("Style", html(&font.subfamily())),
        ("Weight", font.style.weight.to_string()),
        ("Width class", font.style.width.to_string()),
        ("Italic angle", format!("{}\u{b0}", font.style.italic_angle)),
        ("Units per em", m.units_per_em.to_string()),
        ("Ascent", m.ascent.to_string()),
        ("Descent", m.descent.to_string()),
        ("Line gap", m.line_gap.to_string()),
        ("Cap height", m.cap_height.to_string()),
        ("x-height", m.x_height.to_string()),
        ("Underline", format!("{} / {}", m.underline_position, m.underline_thickness)),
        ("Glyphs", font.glyphs.len().to_string()),
        ("Encoded characters", encoded.to_string()),
        ("Ligatures", ligatures.to_string()),
        ("Alternates", alternates.to_string()),
    ];
    o.push_str("<section aria-labelledby=\"metrics-h\" class=\"card\">\n<h2 id=\"metrics-h\">Metrics</h2>\n<dl class=\"metrics\">\n");
    for (k, v) in rows {
        let _ = writeln!(o, "<div><dt>{k}</dt><dd>{v}</dd></div>");
    }
    o.push_str("</dl>\n");
    if let Some(r) = unicode_range(font) {
        let _ = writeln!(o, "<p class=\"hint\">Coverage: <code>{}</code></p>", html(&r));
    }
    o.push_str("</section>\n");
}

/// One grid button. `text` is what is drawn; `None` draws a placeholder for blank glyphs.
struct Cell<'a> {
    text: Option<String>,
    name: &'a str,
    codes: String,
    advance: u16,
    entity: String,
    css_escape: String,
    feature: Option<&'a str>,
}

fn cell(o: &mut String, c: &Cell<'_>) {
    let shown = c.text.as_deref().unwrap_or("");
    let label = format!("{}, {}", c.name, c.codes);
    let _ = write!(
        o,
        "<li><button type=\"button\" class=\"cell\" aria-label=\"{}\" data-text=\"{}\" data-name=\"{}\" data-cp=\"{}\" data-adv=\"{}\" data-html=\"{}\" data-css=\"{}\"",
        html(&label),
        html(shown),
        html(c.name),
        html(&c.codes),
        c.advance,
        html(&c.entity),
        html(&c.css_escape),
    );
    if let Some(f) = c.feature {
        let _ = write!(o, " data-feature=\"{}\"", html(f));
    }
    o.push('>');
    match &c.text {
        Some(t) => {
            let _ = write!(o, "<span class=\"g\" aria-hidden=\"true\"");
            if let Some(f) = c.feature {
                let _ = write!(o, " style=\"font-feature-settings:'{}' 1\"", html(f));
            }
            let _ = write!(o, ">{}</span>", html(t));
        }
        None => o.push_str("<span class=\"g blank\" aria-hidden=\"true\">blank</span>"),
    }
    let _ = writeln!(
        o,
        "<span class=\"cp\">{}</span><span class=\"nm\">{}</span></button></li>",
        html(&c.codes),
        html(c.name)
    );
}

fn glyph_grid(o: &mut String, font: &Font) {
    let mut encoded: Vec<&Glyph> = font.glyphs.iter().filter(|g| !g.codepoints.is_empty()).collect();
    encoded.sort_by_key(|g| g.codepoints[0]);
    o.push_str("<section id=\"glyphs\" aria-labelledby=\"glyphs-h\" class=\"card\">\n");
    let _ = writeln!(o, "<h2 id=\"glyphs-h\">Glyphs <span class=\"count\">{}</span></h2>", encoded.len());
    o.push_str("<div class=\"layout\">\n<ul class=\"grid\">\n");
    for g in encoded {
        let first = g.codepoints[0];
        cell(
            o,
            &Cell {
                text: display(&[first]),
                name: &g.name,
                codes: g.codepoints.iter().map(|c| cp_label(*c)).collect::<Vec<_>>().join(" \u{b7} "),
                advance: g.advance,
                entity: g.codepoints.iter().map(|c| format!("&#x{:X};", *c as u32)).collect(),
                css_escape: g.codepoints.iter().map(|c| format!("\\{:X}", *c as u32)).collect::<Vec<_>>().join(" "),
                feature: None,
            },
        );
    }
    o.push_str("</ul>\n");
    o.push_str(
        "<aside id=\"detail\" class=\"detail\" aria-live=\"polite\"><p class=\"hint\">Select a glyph to see its details.</p></aside>\n</div>\n</section>\n",
    );
}

fn ligatures_and_alternates(o: &mut String, font: &Font) {
    let ligs: Vec<&Glyph> = font.glyphs.iter().filter(|g| g.ligature.is_some()).collect();
    if !ligs.is_empty() {
        o.push_str("<section aria-labelledby=\"lig-h\" class=\"card\">\n");
        let _ = writeln!(
            o,
            "<h2 id=\"lig-h\">Ligatures <span class=\"count\">{}</span></h2>\n<ul class=\"grid\">",
            ligs.len()
        );
        for g in ligs {
            let seq = g.ligature.as_deref().unwrap_or(&[]);
            cell(
                o,
                &Cell {
                    text: display(seq),
                    name: &g.name,
                    codes: seq.iter().map(|c| cp_label(*c)).collect::<Vec<_>>().join(" + "),
                    advance: g.advance,
                    entity: seq.iter().map(|c| format!("&#x{:X};", *c as u32)).collect(),
                    css_escape: seq.iter().map(|c| format!("\\{:X}", *c as u32)).collect::<Vec<_>>().join(" "),
                    feature: Some("liga"),
                },
            );
        }
        o.push_str("</ul>\n</section>\n");
    }
    let alts: Vec<&Glyph> = font.glyphs.iter().filter(|g| g.alternate_of.is_some()).collect();
    if !alts.is_empty() {
        o.push_str("<section aria-labelledby=\"alt-h\" class=\"card\">\n");
        let _ = writeln!(
            o,
            "<h2 id=\"alt-h\">Alternates <span class=\"count\">{}</span></h2>\n<ul class=\"grid\">",
            alts.len()
        );
        for g in alts {
            let base = g
                .alternate_of
                .as_deref()
                .and_then(|n| font.glyph_by_name(n))
                .and_then(|(_, b)| b.codepoints.first().copied());
            let feature = g.feature.as_deref().unwrap_or("salt");
            cell(
                o,
                &Cell {
                    text: base.and_then(|c| display(&[c])),
                    name: &g.name,
                    codes: format!("{} (feature {})", base.map_or_else(|| "unencoded".to_string(), cp_label), feature),
                    advance: g.advance,
                    entity: base.map(|c| format!("&#x{:X};", c as u32)).unwrap_or_default(),
                    css_escape: base.map(|c| format!("\\{:X}", c as u32)).unwrap_or_default(),
                    feature: Some(feature),
                },
            );
        }
        o.push_str("</ul>\n</section>\n");
    }
}

/// `http(s)` URLs without whitespace or control characters; anything else is shown as text only.
fn safe_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn about(o: &mut String, font: &Font) {
    let n = &font.names;
    let link = |text: &str, url: &str| -> String {
        if safe_link(url) {
            format!(
                "<a href=\"{}\" rel=\"noopener noreferrer\">{}</a>",
                html(url),
                html(if text.is_empty() { url } else { text })
            )
        } else {
            html(if text.is_empty() { url } else { text })
        }
    };
    let rows: Vec<(&str, String)> = [
        ("Designer", if n.designer.is_empty() { String::new() } else { link(&n.designer, &n.designer_url) }),
        (
            "Designer URL",
            if n.designer.is_empty() && !n.designer_url.is_empty() { link("", &n.designer_url) } else { String::new() },
        ),
        ("Manufacturer", if n.manufacturer.is_empty() { String::new() } else { link(&n.manufacturer, &n.vendor_url) }),
        ("License", if n.license.is_empty() { String::new() } else { link(&n.license, &n.license_url) }),
        (
            "License URL",
            if n.license.is_empty() && !n.license_url.is_empty() { link("", &n.license_url) } else { String::new() },
        ),
        ("Copyright", html(&n.copyright)),
        ("Trademark", html(&n.trademark)),
        ("Description", html(&n.description)),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .collect();
    if rows.is_empty() {
        return;
    }
    o.push_str("<section aria-labelledby=\"about-h\" class=\"card\">\n<h2 id=\"about-h\">About this font</h2>\n<dl class=\"about\">\n");
    for (k, v) in rows {
        let _ = writeln!(o, "<div><dt>{k}</dt><dd>{v}</dd></div>");
    }
    o.push_str("</dl>\n</section>\n");
}

fn usage(o: &mut String, font: &Font, cfg: &Config, artifacts: &[Artifact]) {
    if let Ok(sheet) = css(font, cfg, artifacts) {
        o.push_str("<section aria-labelledby=\"css-h\" class=\"card\">\n<h2 id=\"css-h\">CSS</h2>\n");
        let _ = writeln!(o, "<pre class=\"code\" tabindex=\"0\"><code>{}</code></pre>\n</section>", html(&sheet));
    }
}

const DARK_VARS: &str =
    "--bg:#121316;--fg:#ececef;--muted:#9a9aa6;--card:#1b1c21;--line:#33343c;--accent:#9db4ff;--accent-fg:#0d1020;";

const STYLE: &str = r#":root{color-scheme:light dark;--bg:#fafaf8;--fg:#17181c;--muted:#5b5d68;--card:#fff;--line:#dcdce2;--accent:#2f4bd0;--accent-fg:#fff;--ui:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif}
@media (prefers-color-scheme:dark){:root:not([data-theme]){/*DARK*/}}
:root[data-theme="light"]{color-scheme:light}
:root[data-theme="dark"]{color-scheme:dark;/*DARK*/}
*,*::before,*::after{box-sizing:border-box}
html{-webkit-text-size-adjust:100%}
body{margin:0;background:var(--bg);color:var(--fg);font:1rem/1.5 var(--ui)}
.skip{position:absolute;left:-999px;top:0;background:var(--accent);color:var(--accent-fg);padding:.5rem 1rem;z-index:10}
.skip:focus{left:0}
.sr{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}
.top{display:flex;gap:1rem;align-items:flex-start;justify-content:space-between;flex-wrap:wrap;padding:clamp(1rem,4vw,2.5rem) clamp(1rem,4vw,2.5rem) 0;max-width:80rem;margin:0 auto}
.family{font:normal clamp(2.5rem,9vw,6rem)/1.05 "mf-specimen",var(--ui);margin:0;overflow-wrap:anywhere}
.sub{margin:.5rem 0 0;color:var(--muted)}
main{max-width:80rem;margin:0 auto;padding:clamp(1rem,4vw,2.5rem);display:grid;gap:1.5rem}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:clamp(1rem,3vw,1.75rem);min-width:0}
h2{font-size:1.1rem;margin:0 0 1rem;letter-spacing:.01em}
.count{color:var(--muted);font-weight:400;font-size:.9rem;margin-left:.35rem}
.btn{font:inherit;color:var(--fg);background:var(--card);border:1px solid var(--line);border-radius:.5rem;padding:.6rem 1rem;min-height:2.75rem;cursor:pointer}
.btn:hover{border-color:var(--accent)}
:focus-visible{outline:3px solid var(--accent);outline-offset:2px}
.controls{display:flex;align-items:center;gap:.75rem;margin-bottom:.75rem}
.controls input[type=range]{flex:1;min-width:6rem;accent-color:var(--accent);min-height:2.75rem}
output{min-width:4.5rem;color:var(--muted);font-variant-numeric:tabular-nums}
.tester{display:block;width:100%;min-height:8rem;resize:vertical;font-family:"mf-specimen",var(--ui);font-kerning:normal;font-feature-settings:"kern";line-height:1.25;color:var(--fg);background:var(--bg);border:1px solid var(--line);border-radius:.5rem;padding:.75rem 1rem}
.hint{color:var(--muted);font-size:.9rem;margin:.75rem 0 0}
.notice{margin:0;padding:.75rem 1rem;border:1px solid var(--line);border-radius:.5rem;background:var(--card)}
.metrics,.about{display:grid;grid-template-columns:repeat(auto-fill,minmax(11rem,1fr));gap:.75rem 1.25rem;margin:0}
.about{grid-template-columns:1fr}
.metrics div,.about div{min-width:0}
dt{color:var(--muted);font-size:.85rem}
dd{margin:0;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}
a{color:var(--accent)}
.layout{display:grid;grid-template-columns:minmax(0,1fr);gap:1rem}
@media (min-width:60rem){.layout{grid-template-columns:minmax(0,1fr) 18rem}.detail{position:sticky;top:1rem;align-self:start}}
.grid{list-style:none;margin:0;padding:0;display:grid;grid-template-columns:repeat(auto-fill,minmax(7.5rem,1fr));gap:.5rem}
.cell{width:100%;min-height:7rem;display:flex;flex-direction:column;align-items:center;justify-content:space-between;gap:.25rem;padding:.5rem;font:inherit;color:var(--fg);background:var(--bg);border:1px solid var(--line);border-radius:.5rem;cursor:pointer}
.cell:hover,.cell[aria-pressed=true]{border-color:var(--accent)}
.g{font:normal clamp(2rem,6vw,3rem)/1.2 "mf-specimen",var(--ui);max-width:100%;overflow:hidden;text-overflow:clip;white-space:nowrap}
.g.blank{font:.8rem var(--ui);color:var(--muted);align-self:center;margin:auto}
.cp,.nm{font-size:.72rem;color:var(--muted);max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.detail{border:1px dashed var(--line);border-radius:.5rem;padding:1rem;min-width:0}
.detail .big{font:normal 7rem/1.2 "mf-specimen",var(--ui);text-align:center;overflow:hidden}
.detail dl{margin:.75rem 0 0;display:grid;gap:.5rem}
.detail code,.hint code{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:.85rem;overflow-wrap:anywhere}
.code{margin:0;overflow:auto;background:var(--bg);border:1px solid var(--line);border-radius:.5rem;padding:1rem;font:.85rem/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
.foot{max-width:80rem;margin:0 auto;padding:0 clamp(1rem,4vw,2.5rem) 2rem;color:var(--muted);font-size:.85rem}
@media (prefers-reduced-motion:reduce){*{transition:none!important;animation:none!important}}
"#;

/// Extra rules for a multi-weight page: the chosen weight (`--mf-w`) drives every sample.
const WEIGHT_STYLE: &str = r#".family,.tester,.g,.detail .big{font-weight:var(--mf-w,400)}
.insts{flex-wrap:wrap}
.inst[aria-pressed=true]{border-color:var(--accent);border-width:2px}
"#;

/// The Italic checkbox switches every sample to the italic faces.
const ITALIC_STYLE: &str = r#".mf-italic .family,.mf-italic .tester,.mf-italic .g,.mf-italic .detail .big{font-style:italic}
"#;

const ITALIC_SCRIPT: &str = r#"var it=d.getElementById('italic');
if(it)it.addEventListener('change',function(){r.classList.toggle('mf-italic',it.checked);});
"#;

/// Weight controls: slider (variable font) and named-weight buttons. Runs inside the main IIFE.
const WEIGHT_SCRIPT: &str = r#"var w=d.getElementById('weight'),wo=d.getElementById('weight-out'),insts=d.querySelectorAll('.inst');
function setw(v){v=String(v);r.style.setProperty('--mf-w',v);
if(w){t.style.fontVariationSettings='"wght" '+v;}
insts.forEach(function(b){if(b.dataset.weight===v)b.setAttribute('aria-pressed','true');else b.removeAttribute('aria-pressed');});
if(w){w.value=v;wo.textContent=v;}}
if(w)w.addEventListener('input',function(){setw(w.value);});
insts.forEach(function(b){b.addEventListener('click',function(){setw(b.dataset.weight);});});
var first=insts.length?insts[0].dataset.weight:'400';
setw(w?w.value:(d.querySelector('.inst[data-weight="400"]')?'400':first));
"#;

const SCRIPT: &str = r#"(function(){
var d=document,r=d.documentElement;
var t=d.getElementById('tester'),s=d.getElementById('size'),out=d.getElementById('size-out');
function size(){t.style.fontSize=s.value+'px';out.textContent=s.value+' px';}
s.addEventListener('input',size);size();
var detail=d.getElementById('detail'),active=null;
function row(k,v){var w=d.createElement('div'),a=d.createElement('dt'),b=d.createElement('dd'),c=d.createElement('code');a.textContent=k;c.textContent=v;b.appendChild(c);w.appendChild(a);w.appendChild(b);return w;}
d.querySelectorAll('#glyphs .cell').forEach(function(b){b.addEventListener('click',function(){
if(active)active.removeAttribute('aria-pressed');active=b;b.setAttribute('aria-pressed','true');
var big=d.createElement('div');big.className='big';big.setAttribute('aria-hidden','true');big.textContent=b.dataset.text||'';
var dl=d.createElement('dl');
[['Name',b.dataset.name],['Code point',b.dataset.cp],['Advance',b.dataset.adv],['HTML',b.dataset.html],['CSS',b.dataset.css]].forEach(function(p){if(p[1])dl.appendChild(row(p[0],p[1]));});
detail.textContent='';detail.appendChild(big);detail.appendChild(dl);
});});
var btn=d.getElementById('theme'),modes=['auto','light','dark'],i=0;
btn.addEventListener('click',function(){i=(i+1)%3;var m=modes[i];
if(m==='auto')r.removeAttribute('data-theme');else r.setAttribute('data-theme',m);
btn.textContent='Theme: '+m;});
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfont;

    fn page(embed: Option<(Format, &[u8])>) -> String {
        let mut cfg = Config::default();
        cfg.web.url_prefix = "/fonts/".into();
        specimen_with_font(
            &testfont::font(),
            &cfg,
            &testfont::artifacts(&[Format::Ttf, Format::Woff, Format::Woff2]),
            embed,
        )
        .unwrap()
    }

    #[test]
    fn the_tester_offers_an_italic_toggle_only_when_there_is_an_italic() {
        let cfg = Config::default();
        let mut font = testfont::weighted_font();
        font.style.italic = false;
        let upright = testfont::weighted_artifacts(&[Format::Woff2, Format::Ttf], true, true);
        let plain = specimen(&font, &cfg, &upright).unwrap();
        assert!(!plain.contains("id=\"italic\""), "no toggle without an italic");
        let both = specimen(&font, &cfg, &testfont::with_italics(upright)).unwrap();
        assert!(both.contains("id=\"italic\""), "{}", &both[..2000]);
        assert!(both.contains("font-style:italic") || both.contains("font-style: italic"));
        assert!(both.contains("TestSans-Italic-VF.woff2") && both.contains("TestSans-VF.woff2"));
        assert!(!both.contains("src=\"http") && !both.contains("<link"));
    }

    #[test]
    fn embeds_font_as_data_uri() {
        let s = page(Some((Format::Woff2, b"fontbytes")));
        assert!(s.contains("url(\"data:font/woff2;base64,Zm9udGJ5dGVz\") format(\"woff2\")"));
        assert!(!s.contains("src:url(\"TestSans"), "no external @font-face reference when embedded");
    }

    #[test]
    fn falls_back_to_relative_url_preferring_woff2() {
        let s = page(None);
        assert!(s.contains("src:url(\"TestSans-BoldItalic.woff2\") format(\"woff2\")"), "{}", &s[..1500]);
        assert!(!s.contains("data:font"));
    }

    #[test]
    fn page_makes_no_external_requests() {
        let s = page(Some((Format::Woff2, b"x")));
        for needle in
            ["<link", "<img", "<iframe", "<script src", "src=\"http", "@import", "url(http", "url(\"http", "<base"]
        {
            assert!(!s.contains(needle), "found `{needle}`");
        }
        assert!(s.starts_with("<!doctype html>"));
        assert!(s.contains("<html lang=\"en\">"));
        assert!(s.contains("name=\"viewport\""));
        assert!(s.contains("prefers-color-scheme:dark"));
    }

    #[test]
    fn user_strings_are_escaped() {
        let mut font = testfont::font();
        font.names.family = "<script>alert(1)</script>".into();
        font.names.description = "\"><img src=x onerror=alert(1)>".into();
        font.glyphs[2].name = "A<b>".into();
        let s = specimen_with_font(&font, &Config::default(), &testfont::artifacts(&[Format::Woff2]), None).unwrap();
        assert!(!s.contains("<script>alert(1)"), "family name must not inject a script");
        assert!(s.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!s.contains("<img src=x"));
        assert!(s.contains("&quot;&gt;&lt;img src=x onerror=alert(1)&gt;"));
        assert!(s.contains("A&lt;b&gt;"));
        // Exactly one real <script> element: ours.
        assert_eq!(s.matches("<script>").count(), 1);
        // The CSS block embeds the family too; it must not be able to close the <style> element.
        assert_eq!(s.matches("</style>").count(), 1);
    }

    #[test]
    fn designer_link_only_for_http_urls() {
        let s = page(None);
        assert!(s.contains("<a href=\"https://example.com/ada?a=1&amp;b=2\" rel=\"noopener noreferrer\">Ada &lt;Lovelace&gt; &amp; &quot;Co&quot;</a>"));
        // license_url in the fixture is `javascript:` and must never become a link.
        assert!(!s.contains("href=\"javascript"));
        assert!(s.contains("<dd>OFL 1.1</dd>"));
    }

    #[test]
    fn grid_lists_every_encoded_glyph_with_codepoints_and_names() {
        let s = page(None);
        for needle in [
            "U+0020 \u{b7} U+00A0",
            "U+0041",
            "U+0042",
            "U+0026 \u{b7} U+003C",
            "U+E000",
            "data-name=\"ampersand\"",
            "data-name=\"uniE000\"",
        ] {
            assert!(s.contains(needle), "missing `{needle}`");
        }
        // Spaces render as a placeholder rather than an invisible cell.
        assert!(s.contains("class=\"g blank\""));
        // .notdef has no code point, so it is not part of the encoded grid.
        assert!(!s.contains("data-name=\".notdef\""));
        assert!(s.contains("Glyphs <span class=\"count\">5</span>"));
    }

    #[test]
    fn ligatures_and_alternates_get_their_own_sections() {
        let s = page(None);
        assert!(s.contains("Ligatures <span class=\"count\">1</span>"));
        assert!(s.contains("U+0066 + U+0069"));
        assert!(s.contains("Alternates <span class=\"count\">1</span>"));
        assert!(s.contains("font-feature-settings:'ss01' 1"));
        assert!(s.contains("U+0041 (feature ss01)"));
    }

    #[test]
    fn tester_kerning_is_explicit() {
        let s = page(None);
        assert!(s.contains("font-kerning:normal;font-feature-settings:\"kern\""));
    }

    #[test]
    fn metrics_and_tester_are_present_and_accessible() {
        let s = page(None);
        assert!(s.contains("<dt>Units per em</dt><dd>1000</dd>"));
        assert!(s.contains("<dt>Cap height</dt><dd>700</dd>"));
        assert!(s.contains("<label for=\"tester\""));
        assert!(s.contains("<label for=\"size\">"));
        assert!(s.contains("type=\"range\""));
        assert!(s.contains("id=\"detail\" class=\"detail\" aria-live=\"polite\""));
        assert!(s.contains("Skip to glyph grid"));
        assert!(s.contains(":focus-visible"));
    }

    #[test]
    fn sample_text_only_uses_drawable_characters() {
        let f = testfont::font();
        // The fixture only has A, B, &, <, space, NBSP, U+E000: too few drawable letters of the
        // pangram, so the fallback lists encoded printable characters.
        let t = sample_text(&f);
        assert!(t.contains('A') && t.contains('B') && !t.contains(' '));
        // Fonts with full Latin get the pangram.
        let mut full = testfont::font();
        full.glyphs[3].codepoints = ('a'..='z').chain('0'..='9').chain(['T']).collect();
        let t = sample_text(&full);
        assert!(t.starts_with("The ") && t.contains("lazy dog"));
    }

    #[test]
    fn css_section_included_and_escaped() {
        let s = page(None);
        assert!(s.contains("&quot;Test Sans&quot;") || s.contains("font-family: &quot;Test Sans&quot;;"));
        assert!(s.contains("@font-face"));
    }

    #[test]
    fn builds_without_any_font_artifacts() {
        let s = specimen_with_font(&testfont::font(), &Config::default(), &[], None).unwrap();
        assert!(s.contains("fallback font"));
        assert!(!s.contains("@font-face{"));
    }

    #[test]
    fn specimen_reads_font_from_output_dir() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("TestSans-BoldItalic.woff2"), b"hello").unwrap();
        let mut cfg = Config::default();
        cfg.output.dir = dir.path().to_path_buf();
        let arts = testfont::artifacts(&[Format::Woff2]);
        let s = specimen(&testfont::font(), &cfg, &arts).unwrap();
        assert!(s.contains("base64,aGVsbG8="), "embedded from disk");
        // Missing file: degrade to a relative reference instead of failing.
        cfg.output.dir = dir.path().join("nope");
        let s = specimen(&testfont::font(), &cfg, &arts).unwrap();
        assert!(s.contains("url(\"TestSans-BoldItalic.woff2\")"));
    }

    #[test]
    fn combining_marks_get_a_base() {
        assert_eq!(display(&['\u{301}']).unwrap(), "\u{25CC}\u{301}");
        assert!(display(&[' ']).is_none());
        assert!(display(&['\u{200B}']).is_none());
        assert_eq!(display(&['f', 'i']).unwrap(), "fi");
    }

    fn weighted_page(variable: bool, statics: bool, files: &[(&str, &[u8])]) -> String {
        let arts = testfont::weighted_artifacts(&[Format::Woff2, Format::Ttf], variable, statics);
        specimen_embedded(&testfont::weighted_font(), &Config::default(), &arts, files).unwrap()
    }

    #[test]
    fn variable_specimen_embeds_the_variable_font_and_has_a_weight_slider() {
        let s = weighted_page(true, true, &[("TestSans-VF.woff2", b"vfbytes"), ("TestSans-Bold.woff2", b"bold")]);
        assert!(s.contains("data:font/woff2;base64,dmZieXRlcw=="), "variable font inlined");
        assert!(!s.contains("base64,Ym9sZA=="), "static instances are not inlined next to a variable font");
        assert!(s.contains("font-weight:300 700;font-style:normal;font-display:block"));
        assert!(s.contains("<input type=\"range\" id=\"weight\" min=\"300\" max=\"700\" step=\"1\" value=\"400\""));
        assert!(s.contains("<label for=\"weight\">Weight</label>"));
        for name in ["Light", "Regular", "Medium", "Bold"] {
            assert!(s.contains("class=\"btn inst\" data-weight=") && s.contains(name));
        }
        assert!(s.contains("fontVariationSettings='\"wght\" '+v") && s.contains("--mf-w"));
        // strict-CSP friendly: still one inline script, no external requests, nothing but our own tags
        assert_eq!(s.matches("<script>").count(), 1);
        for needle in ["<link", "<img", "<iframe", "<script src", "@import", "url(http", "<base"] {
            assert!(!s.contains(needle), "found `{needle}`");
        }
        assert!(s.contains("Light 300 \u{b7} Regular 400 \u{b7} Medium 500 \u{b7} Bold 700"));
    }

    #[test]
    fn static_only_specimen_has_one_face_per_instance_and_no_slider() {
        let s = weighted_page(false, true, &[("TestSans-Bold.woff2", b"bold")]);
        assert_eq!(s.matches("@font-face{font-family:\"mf-specimen\"").count(), 4);
        assert!(
            s.contains("base64,Ym9sZA==")
                && s.contains("src:url(\"TestSans-Light.woff2\") format(\"woff2\");font-weight:300")
        );
        assert!(!s.contains("id=\"weight\""));
        assert!(s.contains("data-weight=\"700\""));
    }

    #[test]
    fn multi_weight_specimen_references_files_when_bytes_are_missing() {
        let s = weighted_page(true, false, &[]);
        assert!(s.contains("src:url(\"TestSans-VF.woff2\") format(\"woff2\");font-weight:300 700"));
        assert!(!s.contains("data:font"));
    }

    #[test]
    fn plain_specimen_is_unchanged_by_the_multi_weight_code() {
        let s = page(None);
        assert!(!s.contains("--mf-w") && !s.contains("id=\"weight\"") && !s.contains("insts"));
        assert!(s.contains("Weight is fixed"));
    }

    #[test]
    fn instance_names_are_escaped_in_the_specimen() {
        let mut font = testfont::weighted_font();
        font.variation.as_mut().unwrap().instances[1].name = "<b>Reg\"</b>".into();
        let arts = testfont::weighted_artifacts(&[Format::Woff2], true, false);
        let s = specimen_embedded(&font, &Config::default(), &arts, &[]).unwrap();
        assert!(!s.contains("<b>Reg") && s.contains("&lt;b&gt;Reg&quot;&lt;/b&gt;"));
    }
}
