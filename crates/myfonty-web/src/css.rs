//! `@font-face` stylesheet generation.

use std::fmt::Write;

use myfonty_model::*;

use crate::escape;
use crate::svgfont::font_id;
use crate::weights::{Groups, fmt_weight, weight_range};

/// CSS `font-stretch` percentage for an OS/2 `usWidthClass` (1..=9).
pub(crate) fn stretch_percent(width_class: u16) -> &'static str {
    match width_class {
        1 => "50%",
        2 => "62.5%",
        3 => "75%",
        4 => "87.5%",
        6 => "112.5%",
        7 => "125%",
        8 => "150%",
        9 => "200%",
        _ => "100%",
    }
}

pub(crate) fn display_keyword(d: FontDisplay) -> &'static str {
    match d {
        FontDisplay::Auto => "auto",
        FontDisplay::Block => "block",
        FontDisplay::Swap => "swap",
        FontDisplay::Fallback => "fallback",
        FontDisplay::Optional => "optional",
    }
}

/// Collapse code points into sorted, merged inclusive ranges.
pub(crate) fn merge_ranges(cps: impl IntoIterator<Item = u32>) -> Vec<(u32, u32)> {
    let mut v: Vec<u32> = cps.into_iter().collect();
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for c in v {
        match out.last_mut() {
            Some(last) if last.1 + 1 == c => last.1 = c,
            _ => out.push((c, c)),
        }
    }
    out
}

/// `unicode-range` value (`U+20-7E, U+A0`) covering every encoded code point, or `None`.
/// Used by both the CSS `@font-face` rule and the SVG `<font-face>`.
pub(crate) fn unicode_range(font: &Font) -> Option<String> {
    let ranges = merge_ranges(font.cmap().into_iter().map(|(c, _)| c as u32));
    if ranges.is_empty() {
        return None;
    }
    let parts: Vec<String> =
        ranges.into_iter().map(|(a, b)| if a == b { format!("U+{a:X}") } else { format!("U+{a:X}-{b:X}") }).collect();
    Some(parts.join(", "))
}

fn url_for(cfg: &Config, a: &Artifact) -> String {
    format!("{}{}", cfg.web.url_prefix, escape::url_path(&a.file_name))
}

/// The `src:` source list entries `(url, format)` for the font files in `artifacts`, in
/// preference order: WOFF2, WOFF, TrueType, OpenType, SVG. EOT is handled separately.
fn sources(font: &Font, cfg: &Config, artifacts: &[&Artifact]) -> Vec<String> {
    let find = |f: Format| artifacts.iter().find(|a| a.format == Some(f));
    let mut out = Vec::new();
    for f in [Format::Woff2, Format::Woff, Format::Ttf, Format::Otf, Format::Svg] {
        if let Some(a) = find(f) {
            let mut url = url_for(cfg, a);
            if f == Format::Svg {
                let _ = write!(url, "#{}", escape::url_path(&font_id(font)));
            }
            out.push(format!("url(\"{}\") format(\"{}\")", escape::css_string(&url), f.css_format()));
        }
    }
    out
}

/// `src:` entries of a variable font: per format a `tech(variations)` source and the older
/// `-variations` format hint that Safari 11-17 and Chrome 62+ understand. WOFF2, WOFF, TrueType.
fn variable_sources(cfg: &Config, artifacts: &[&Artifact]) -> Vec<String> {
    let mut out = Vec::new();
    for f in [Format::Woff2, Format::Woff, Format::Ttf] {
        if let Some(a) = artifacts.iter().find(|a| a.format == Some(f)) {
            let url = escape::css_string(&url_for(cfg, a));
            let hint = f.css_format();
            out.push(format!("url(\"{url}\") format(\"{hint}\") tech(variations)"));
            out.push(format!("url(\"{url}\") format(\"{hint}-variations\")"));
        }
    }
    out
}

/// One `@font-face` rule. `weight` is the `font-weight` descriptor (`400` or `100 900`); `indent`
/// is prepended to every line so a rule can sit inside `@supports`.
fn font_face(
    o: &mut String,
    font: &Font,
    cfg: &Config,
    weight: &str,
    artifacts: &[&Artifact],
    variable: bool,
    indent: &str,
) -> Result<()> {
    let mut srcs = if variable { variable_sources(cfg, artifacts) } else { sources(font, cfg, artifacts) };
    let eot = (!variable)
        .then(|| artifacts.iter().find(|a| a.format == Some(Format::Eot)))
        .flatten()
        .map(|a| escape::css_string(&url_for(cfg, a)));
    if srcs.is_empty() && eot.is_none() {
        return Err(Error::Build("css: no font files among the build artifacts".into()));
    }
    let family = escape::css_string(&font.names.family);
    let style = if font.style.italic { "italic" } else { "normal" };
    let _ = writeln!(o, "{indent}@font-face {{");
    let _ = writeln!(o, "{indent}  font-family: \"{family}\";");
    let _ = writeln!(o, "{indent}  font-style: {style};");
    let _ = writeln!(o, "{indent}  font-weight: {weight};");
    if font.style.width != 5 {
        let _ = writeln!(o, "{indent}  font-stretch: {};", stretch_percent(font.style.width));
    }
    let _ = writeln!(o, "{indent}  font-display: {};", display_keyword(cfg.web.font_display));
    // IE: a plain EOT line first (IE9 compatibility mode), then the full list where IE6-8 read
    // `?#iefix` as part of the URL and newer browsers skip the unknown format() hint.
    if let Some(eot) = &eot {
        let _ = writeln!(o, "{indent}  src: url(\"{eot}\");");
        srcs.insert(0, format!("url(\"{}?#iefix\") format(\"embedded-opentype\")", eot));
    }
    let _ = writeln!(o, "{indent}  src: {};", srcs.join(&format!(",\n{indent}       ")));
    if cfg.web.unicode_range
        && let Some(range) = unicode_range(font)
    {
        let _ = writeln!(o, "{indent}  unicode-range: {range};");
    }
    let _ = writeln!(o, "{indent}}}");
    Ok(())
}

/// Generate the stylesheet: an `@font-face` rule plus a ready-to-use utility class.
///
/// A multi-weight build (artifacts carrying `instance` / `variable`, see `Artifact`) gets
/// * one variable `@font-face` for the family (`font-weight: <min> <max>`), listed first;
/// * one static `@font-face` per instance, same family name, placed inside
///   `@supports not (font-variation-settings: normal)` when a variable font exists, so browsers that
///   understand variable fonts use the single variable file and only browsers that do not fall back
///   to the static files (the two never compete for the same weight). Without a variable font the
///   static faces are plain top-level rules;
/// * one utility class per instance (`.family-light { font-weight: 300 }`).
pub fn css(font: &Font, cfg: &Config, artifacts: &[Artifact]) -> Result<String> {
    let groups = Groups::of(artifacts);
    if !groups.is_plain() {
        return multi_weight_css(font, cfg, &groups);
    }
    let all: Vec<&Artifact> = artifacts.iter().collect();
    let style = if font.style.italic { "italic" } else { "normal" };
    let weight = font.style.weight;
    let mut o = String::new();
    o.push_str("/* @font-face rule and utility class generated by MyFonty. */\n");
    font_face(&mut o, font, cfg, &weight.to_string(), &all, false, "")?;
    o.push('\n');
    utility_class(&mut o, font, &escape::slug(&font.names.family), style, &weight.to_string());
    Ok(o)
}

fn utility_class(o: &mut String, font: &Font, class: &str, style: &str, weight: &str) {
    let family = escape::css_string(&font.names.family);
    let _ = writeln!(o, ".{class} {{");
    let _ = writeln!(o, "  font-family: \"{family}\", sans-serif;");
    let _ = writeln!(o, "  font-style: {style};");
    let _ = writeln!(o, "  font-weight: {weight};");
    o.push_str("}\n");
}

fn multi_weight_css(font: &Font, cfg: &Config, groups: &Groups<'_>) -> Result<String> {
    let style = if font.style.italic { "italic" } else { "normal" };
    let range = weight_range(font);
    let mut o = String::new();
    o.push_str("/* @font-face rules and utility classes generated by MyFonty (multi-weight family). */\n");
    if !groups.variable.is_empty() {
        let weight = match range {
            Some((lo, hi)) => format!("{} {}", fmt_weight(lo), fmt_weight(hi)),
            None => font.style.weight.to_string(),
        };
        o.push_str("/* Variable font: one file covers every weight. Use font-weight: <number>. */\n");
        font_face(&mut o, font, cfg, &weight, &groups.variable, true, "")?;
        o.push('\n');
    }
    let nested = !groups.variable.is_empty();
    if nested && !groups.instances.is_empty() {
        o.push_str("/* Static fonts, only for browsers without variable-font support. */\n");
        o.push_str("@supports not (font-variation-settings: normal) {\n");
    }
    let indent = if nested { "  " } else { "" };
    for (i, (_, weight, files)) in groups.instances.iter().enumerate() {
        if i > 0 {
            o.push('\n');
        }
        font_face(&mut o, font, cfg, &weight.to_string(), files, false, if nested { indent } else { "" })?;
    }
    if nested && !groups.instances.is_empty() {
        o.push_str("}\n");
    }
    o.push('\n');
    let base = escape::slug(&font.names.family);
    utility_class(&mut o, font, &base, style, &font.style.weight.to_string());
    for (name, weight, _) in &groups.instances {
        let class = format!("{base}-{}", escape::slug(name));
        o.push('\n');
        utility_class(&mut o, font, &class, style, &weight.to_string());
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfont;

    #[test]
    fn merges_ranges() {
        assert_eq!(merge_ranges([0x41, 0x42, 0x44, 0x43, 0x20, 0x41]), [(0x20, 0x20), (0x41, 0x44)]);
        assert!(merge_ranges([]).is_empty());
    }

    #[test]
    fn unicode_range_is_compact_uppercase_hex() {
        let f = testfont::font();
        // chars: space, A, B, &, <, U+A0, U+E000
        assert_eq!(unicode_range(&f).unwrap(), "U+20, U+26, U+3C, U+41-42, U+A0, U+E000");
    }

    #[test]
    fn golden_full_stylesheet() {
        let font = testfont::font();
        let mut cfg = Config::default();
        cfg.web.url_prefix = "/fonts/".into();
        cfg.web.unicode_range = true;
        cfg.web.font_display = FontDisplay::Optional;
        let arts =
            testfont::artifacts(&[Format::Ttf, Format::Otf, Format::Woff, Format::Woff2, Format::Eot, Format::Svg]);
        let got = css(&font, &cfg, &arts).unwrap();
        let want = r#"/* @font-face rule and utility class generated by MyFonty. */
@font-face {
  font-family: "Test Sans";
  font-style: italic;
  font-weight: 700;
  font-display: optional;
  src: url("/fonts/TestSans-BoldItalic.eot");
  src: url("/fonts/TestSans-BoldItalic.eot?#iefix") format("embedded-opentype"),
       url("/fonts/TestSans-BoldItalic.woff2") format("woff2"),
       url("/fonts/TestSans-BoldItalic.woff") format("woff"),
       url("/fonts/TestSans-BoldItalic.ttf") format("truetype"),
       url("/fonts/TestSans-BoldItalic.otf") format("opentype"),
       url("/fonts/TestSans-BoldItalic.svg#TestSans-BoldItalic") format("svg");
  unicode-range: U+20, U+26, U+3C, U+41-42, U+A0, U+E000;
}

.test-sans {
  font-family: "Test Sans", sans-serif;
  font-style: italic;
  font-weight: 700;
}
"#;
        assert_eq!(got, want);
    }

    #[test]
    fn minimal_woff2_only_has_no_eot_or_unicode_range() {
        let got = css(&testfont::font(), &Config::default(), &testfont::artifacts(&[Format::Woff2])).unwrap();
        assert!(got.contains("  src: url(\"TestSans-BoldItalic.woff2\") format(\"woff2\");\n"));
        assert!(!got.contains("eot") && !got.contains("iefix"));
        assert!(!got.contains("unicode-range"));
        assert!(got.contains("font-display: swap;"));
        assert_eq!(got.matches("src:").count(), 1);
    }

    #[test]
    fn family_and_urls_are_escaped() {
        let mut font = testfont::font();
        font.names.family = "Evil\"}</style><b>\\".into();
        let mut cfg = Config::default();
        cfg.web.url_prefix = "https://cdn.example.com/a b/".into();
        let mut arts = testfont::artifacts(&[Format::Woff2]);
        arts[0].file_name = "we ird\"name.woff2".into();
        let got = css(&font, &cfg, &arts).unwrap();
        assert!(got.contains(r#"font-family: "Evil\"}\3C /style\3E \3C b\3E \\";"#), "{got}");
        assert!(!got.contains("</style>"));
        assert!(got.contains(r#"url("https://cdn.example.com/a b/we%20ird%22name.woff2")"#), "{got}");
    }

    #[test]
    fn stretch_emitted_only_when_not_normal() {
        let mut font = testfont::font();
        font.style.width = 3;
        let got = css(&font, &Config::default(), &testfont::artifacts(&[Format::Woff2])).unwrap();
        assert!(got.contains("font-stretch: 75%;"));
    }

    #[test]
    fn no_font_files_is_an_error() {
        assert!(css(&testfont::font(), &Config::default(), &[]).is_err());
        let only_css = [Artifact { file_name: "x.css".into(), size: 1, ..Default::default() }];
        assert!(css(&testfont::font(), &Config::default(), &only_css).is_err());
    }

    #[test]
    fn variable_font_face_comes_first_with_static_fallbacks_in_supports_block() {
        let font = testfont::weighted_font();
        let cfg = Config::default();
        let arts = testfont::weighted_artifacts(&[Format::Ttf, Format::Woff2, Format::Eot], true, true);
        let got = css(&font, &cfg, &arts).unwrap();
        let vf = got.find("font-weight: 300 700;").expect("variable range");
        let supports = got.find("@supports not (font-variation-settings: normal) {").expect("fallback block");
        assert!(vf < supports, "{got}");
        // variable sources: tech() and the legacy hint, WOFF2 then TrueType; never EOT
        assert!(got.contains("src: url(\"TestSans-VF.woff2\") format(\"woff2\") tech(variations),\n       url(\"TestSans-VF.woff2\") format(\"woff2-variations\"),\n       url(\"TestSans-VF.ttf\") format(\"truetype\") tech(variations),\n       url(\"TestSans-VF.ttf\") format(\"truetype-variations\");"), "{got}");
        assert!(!got.contains("VF.eot"));
        // one static rule per instance, in weight order, all inside the @supports block
        let block = &got[supports..got.find("\n.test-sans {").unwrap()];
        for w in [300, 400, 500, 700] {
            assert_eq!(block.matches(&format!("  font-weight: {w};")).count(), 1, "{w}: {block}");
        }
        assert!(block.find("font-weight: 300;").unwrap() < block.find("font-weight: 700;").unwrap());
        assert!(block.contains("    src: url(\"TestSans-Light.eot\");"), "EOT stays for the static faces: {block}");
        assert_eq!(got.matches("@font-face {").count(), 5);
        // utility classes: base + one per instance
        assert!(got.contains(
            ".test-sans {\n  font-family: \"Test Sans\", sans-serif;\n  font-style: italic;\n  font-weight: 400;\n}"
        ));
        assert!(got.contains(".test-sans-light {") && got.contains(".test-sans-bold {"));
        // braces balance
        assert_eq!(got.matches('{').count(), got.matches('}').count());
    }

    #[test]
    fn static_instances_without_variable_font_are_plain_top_level_rules() {
        let font = testfont::weighted_font();
        let arts = testfont::weighted_artifacts(&[Format::Ttf, Format::Woff2], false, true);
        let got = css(&font, &Config::default(), &arts).unwrap();
        assert!(!got.contains("@supports") && !got.contains("variations"));
        assert_eq!(got.matches("@font-face {").count(), 4);
        assert!(got.contains("  font-weight: 700;\n"));
        assert!(got.contains("src: url(\"TestSans-Bold.woff2\") format(\"woff2\"),\n       url(\"TestSans-Bold.ttf\") format(\"truetype\");"));
    }

    #[test]
    fn variable_only_has_a_single_face_and_no_supports_block() {
        let font = testfont::weighted_font();
        let arts = testfont::weighted_artifacts(&[Format::Woff2], true, false);
        let got = css(&font, &Config::default(), &arts).unwrap();
        assert_eq!(got.matches("@font-face {").count(), 1);
        assert!(!got.contains("@supports"));
        assert!(got.contains("font-weight: 300 700;"));
    }

    #[test]
    fn variable_face_honours_prefix_range_and_unicode_range() {
        let font = testfont::weighted_font();
        let mut cfg = Config::default();
        cfg.web.url_prefix = "/f/".into();
        cfg.web.unicode_range = true;
        let arts = testfont::weighted_artifacts(&[Format::Woff2], true, false);
        let got = css(&font, &cfg, &arts).unwrap();
        assert!(got.contains("url(\"/f/TestSans-VF.woff2\") format(\"woff2\") tech(variations)"));
        assert!(got.contains("unicode-range: U+20"));
    }
}
