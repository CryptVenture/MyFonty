//! SVG 1.1 `<font>` generation (legacy WebKit/iOS < 5, Opera Mini, ...).

use std::fmt::Write;

use myfonty_model::kurbo::{BezPath, PathEl};
use myfonty_model::*;

use crate::css::{stretch_percent, unicode_range};
use crate::escape::{is_xml_char, xml_attr, xml_text};

/// XML `id` of the `<font>` element, also the `#fragment` the CSS `src:` points to.
/// Derived from the output basename and always a valid XML name.
pub(crate) fn font_id(font: &Font) -> String {
    let base = font.file_basename(None);
    match base.chars().next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => base,
        _ => format!("f{base}"),
    }
}

/// Number with at most two decimals, no exponent, no trailing zeros, no `-0`.
pub(crate) fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 {
        return "0".into();
    }
    let mut s = format!("{r:.2}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// Path data in font coordinates (y up), the system SVG `<glyph d>` expects.
pub(crate) fn path_data(path: &BezPath) -> String {
    let mut d = String::new();
    let pt = |d: &mut String, cmd: char, pts: &[myfonty_model::kurbo::Point]| {
        d.push(cmd);
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                d.push(' ');
            }
            let _ = write!(d, "{} {}", num(p.x), num(p.y));
        }
    };
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => pt(&mut d, 'M', &[*p]),
            PathEl::LineTo(p) => pt(&mut d, 'L', &[*p]),
            PathEl::QuadTo(a, b) => pt(&mut d, 'Q', &[*a, *b]),
            PathEl::CurveTo(a, b, c) => pt(&mut d, 'C', &[*a, *b, *c]),
            PathEl::ClosePath => d.push('Z'),
        }
    }
    d
}

fn width_keyword(width_class: u16) -> &'static str {
    match width_class {
        1 => "ultra-condensed",
        2 => "extra-condensed",
        3 => "condensed",
        4 => "semi-condensed",
        6 => "semi-expanded",
        7 => "expanded",
        8 => "extra-expanded",
        9 => "ultra-expanded",
        _ => "normal",
    }
}

/// Append ` name="value"` when `value` is non-empty.
fn attr(o: &mut String, name: &str, value: &str) {
    if !value.is_empty() {
        let _ = write!(o, " {name}=\"{}\"", xml_attr(value));
    }
}

/// Already-escaped `unicode` attribute value for the glyph's characters, if XML can carry them
/// all. Only ASCII graphic characters are written literally; everything else (spaces, NBSP,
/// private-use and other invisible characters) becomes an explicit character reference.
fn unicode_attr(chars: &[char]) -> Option<String> {
    if chars.is_empty() || !chars.iter().all(|c| is_xml_char(*c)) {
        return None;
    }
    let mut s = String::new();
    for &c in chars {
        if c.is_ascii_graphic() {
            s.push_str(&xml_attr(c.encode_utf8(&mut [0; 4])));
        } else {
            let _ = write!(s, "&#x{:X};", c as u32);
        }
    }
    Some(s)
}

fn glyph_element(o: &mut String, g: &Glyph, unicode: Option<&str>, with_name: bool) {
    o.push_str("<glyph");
    if let Some(u) = unicode {
        let _ = write!(o, " unicode=\"{u}\"");
    }
    if with_name {
        attr(o, "glyph-name", &g.name);
    }
    let _ = write!(o, " horiz-adv-x=\"{}\"", g.advance);
    attr(o, "d", &path_data(&g.outline));
    o.push_str(" />\n");
}

/// Generate the SVG font document. Output is deterministic: the same `Font` always yields
/// identical bytes.
pub fn svg_font(font: &Font) -> Result<String> {
    let m = &font.metrics;
    let notdef = font.glyphs.first();
    let id = font_id(font);

    let mut o = String::new();
    o.push_str("<?xml version=\"1.0\" standalone=\"no\"?>\n");
    o.push_str(
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n",
    );
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\">\n");
    let meta: Vec<&str> = [&font.names.copyright, &font.names.license, &font.names.license_url]
        .into_iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    if !meta.is_empty() {
        let _ = writeln!(o, "<metadata>{}</metadata>", xml_text(&meta.join("\n")));
    }
    o.push_str("<defs>\n");
    let _ = writeln!(
        o,
        "<font id=\"{}\" horiz-adv-x=\"{}\">",
        xml_attr(&id),
        notdef.map_or(m.units_per_em / 2, |g| g.advance)
    );

    // <font-face>
    let mut bbox: Option<[f64; 4]> = None;
    for r in font.glyphs.iter().filter_map(Glyph::bounds) {
        bbox = Some(match bbox {
            None => [r.x0, r.y0, r.x1, r.y1],
            Some(b) => [b[0].min(r.x0), b[1].min(r.y0), b[2].max(r.x1), b[3].max(r.y1)],
        });
    }
    o.push_str("<font-face");
    attr(&mut o, "font-family", &font.names.family);
    let _ = write!(o, " font-weight=\"{}\"", font.style.weight);
    attr(&mut o, "font-style", if font.style.italic { "italic" } else { "normal" });
    if font.style.width != 5 {
        attr(&mut o, "font-stretch", width_keyword(font.style.width));
        debug_assert!(!stretch_percent(font.style.width).is_empty());
    }
    let _ = write!(o, " units-per-em=\"{}\"", m.units_per_em);
    o.push_str(" panose-1=\"0 0 0 0 0 0 0 0 0 0\"");
    // The de-facto convention (FontForge, IcoMoon, svgicons2svgfont): descent is negative.
    let _ = write!(o, " ascent=\"{}\" descent=\"{}\"", m.ascent, -i32::from(m.descent));
    let _ = write!(o, " x-height=\"{}\" cap-height=\"{}\"", m.x_height, m.cap_height);
    o.push_str(" alphabetic=\"0\"");
    let _ =
        write!(o, " underline-position=\"{}\" underline-thickness=\"{}\"", m.underline_position, m.underline_thickness);
    if let Some(b) = bbox {
        let _ = write!(o, " bbox=\"{} {} {} {}\"", num(b[0]), num(b[1]), num(b[2]), num(b[3]));
    }
    if let Some(r) = unicode_range(font) {
        attr(&mut o, "unicode-range", &r);
    }
    o.push_str(" />\n");

    // <missing-glyph> from .notdef
    o.push_str("<missing-glyph");
    if let Some(g) = notdef {
        let _ = write!(o, " horiz-adv-x=\"{}\"", g.advance);
        attr(&mut o, "d", &path_data(&g.outline));
    }
    o.push_str(" />\n");

    // Ligatures first: renderers pick the first matching glyph, so longer sequences must precede
    // the single-character glyphs they start with.
    let rest = font.glyphs.iter().skip(1);
    for g in rest.clone().filter(|g| g.ligature.is_some()) {
        let u = g.ligature.as_deref().and_then(unicode_attr);
        glyph_element(&mut o, g, u.as_deref(), true);
    }
    for g in rest.filter(|g| g.ligature.is_none()) {
        if g.codepoints.is_empty() {
            glyph_element(&mut o, g, None, true);
            continue;
        }
        // A multi-character `unicode` means ligature in SVG fonts, so each alias gets its own glyph.
        let mut named = true;
        let mut emitted = false;
        for &c in &g.codepoints {
            if let Some(u) = unicode_attr(&[c]) {
                glyph_element(&mut o, g, Some(&u), named);
                named = false;
                emitted = true;
            }
        }
        if !emitted {
            glyph_element(&mut o, g, None, true);
        }
    }
    for (l, r, k) in svg_kerns(font) {
        let _ = writeln!(o, "<hkern g1=\"{}\" g2=\"{}\" k=\"{k}\" />", xml_attr(l), xml_attr(r));
    }
    o.push_str("</font>\n</defs>\n</svg>\n");
    Ok(o)
}

/// Kerning pairs as `(left glyph name, right glyph name, k)` in glyph-id order. SVG 1.1 `k` is
/// the amount to *reduce* the advance by, so it is the negated model value. Pairs whose glyph
/// names do not exist, `.notdef` (the `<missing-glyph>` has no name to match) and zero values are
/// skipped; for repeated pairs the last one wins, like the sfnt writers.
pub(crate) fn svg_kerns(font: &Font) -> Vec<(&str, &str, i32)> {
    let mut ids: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, g) in font.glyphs.iter().enumerate() {
        ids.entry(g.name.as_str()).or_insert(i);
    }
    let mut map = std::collections::BTreeMap::new();
    for p in &font.kerning {
        if let (Some(&l), Some(&r)) = (ids.get(p.left.as_str()), ids.get(p.right.as_str())) {
            map.insert((l, r), i32::from(p.value));
        }
    }
    map.into_iter()
        .filter(|((l, r), v)| *l != 0 && *r != 0 && *v != 0)
        .map(|((l, r), v)| (font.glyphs[l].name.as_str(), font.glyphs[r].name.as_str(), -v))
        .collect()
}

/// Number of distinct non-zero, resolvable kerning pairs (what the manifest reports).
pub(crate) fn kerning_pair_count(font: &Font) -> usize {
    let mut ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    ids.extend(font.glyphs.iter().map(|g| g.name.as_str()));
    let mut map = std::collections::BTreeMap::new();
    for p in &font.kerning {
        if ids.contains(p.left.as_str()) && ids.contains(p.right.as_str()) {
            map.insert((p.left.as_str(), p.right.as_str()), p.value);
        }
    }
    map.values().filter(|v| **v != 0).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfont;

    #[test]
    fn number_formatting() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(12.0), "12");
        assert_eq!(num(12.5), "12.5");
        assert_eq!(num(0.30000000000000004), "0.3");
        assert_eq!(num(-100.254), "-100.25");
        assert_eq!(num(1e-9), "0");
        assert_eq!(num(123456.789), "123456.79");
    }

    #[test]
    fn golden_svg_font() {
        let got = svg_font(&testfont::font()).unwrap();
        let want = r##"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg xmlns="http://www.w3.org/2000/svg" version="1.1">
<metadata>Copyright (c) 2025
OFL 1.1
javascript:alert(1)</metadata>
<defs>
<font id="TestSans-BoldItalic" horiz-adv-x="500">
<font-face font-family="Test Sans" font-weight="700" font-style="italic" units-per-em="1000" panose-1="0 0 0 0 0 0 0 0 0 0" ascent="800" descent="-200" x-height="500" cap-height="700" alphabetic="0" underline-position="-100" underline-thickness="50" bbox="0 -75.09 640 720" unicode-range="U+20, U+26, U+3C, U+41-42, U+A0, U+E000" />
<missing-glyph horiz-adv-x="500" d="M50 0L450 0L450 700L50 700Z" />
<glyph unicode="fi" glyph-name="f_i" horiz-adv-x="650" d="M10 0L640 0L640 720L10 720Z" />
<glyph unicode="&#x20;" glyph-name="space" horiz-adv-x="250" />
<glyph unicode="&#xA0;" horiz-adv-x="250" />
<glyph unicode="A" glyph-name="A" horiz-adv-x="600" d="M0 0L300 700L600 0Z" />
<glyph unicode="B" glyph-name="B" horiz-adv-x="600" d="M50 0Q300 400.5 550 0C400 -100 200 -100.25 50 0Z" />
<glyph unicode="&#xE000;" glyph-name="uniE000" horiz-adv-x="500" d="M0 0L500 0L500 500L0 500Z" />
<glyph unicode="&amp;" glyph-name="ampersand" horiz-adv-x="640" d="M5 0L600 0L600 700L5 700Z" />
<glyph unicode="&lt;" horiz-adv-x="640" d="M5 0L600 0L600 700L5 700Z" />
<glyph glyph-name="A.ss01" horiz-adv-x="620" d="M0 0L620 0L620 700L0 700Z" />
</font>
</defs>
</svg>
"##;
        assert_eq!(got, want);
    }

    #[test]
    fn hkern_k_is_the_positive_reduction() {
        let mut f = testfont::font();
        f.kerning = vec![
            KernPair { left: "A".into(), right: "B".into(), value: -80 },
            KernPair { left: "B".into(), right: "A".into(), value: 25 },
            KernPair { left: "A".into(), right: "nope".into(), value: -9 },
            KernPair { left: "A".into(), right: "A".into(), value: 0 },
            KernPair { left: ".notdef".into(), right: "A".into(), value: -5 },
        ];
        let s = svg_font(&f).unwrap();
        assert!(s.contains("<hkern g1=\"A\" g2=\"B\" k=\"80\" />\n"), "{s}");
        assert!(s.contains("<hkern g1=\"B\" g2=\"A\" k=\"-25\" />\n"));
        assert_eq!(s.matches("<hkern").count(), 2);
        assert!(s.find("<hkern").unwrap() > s.rfind("<glyph").unwrap());
        assert_eq!(kerning_pair_count(&f), 3);
        assert!(!svg_font(&testfont::font()).unwrap().contains("hkern"));
    }

    #[test]
    fn deterministic() {
        let f = testfont::font();
        assert_eq!(svg_font(&f).unwrap(), svg_font(&f).unwrap());
    }

    #[test]
    fn output_is_well_formed_xml_even_with_hostile_names() {
        let mut f = testfont::font();
        f.names.family = "A\"<&>'\u{1}B".into();
        f.glyphs[3].name = "x\"y".into();
        let s = svg_font(&f).unwrap();
        assert!(s.contains("font-family=\"A&quot;&lt;&amp;&gt;&apos;B\""));
        assert!(s.contains("glyph-name=\"x&quot;y\""));
        assert!(!s.contains('\u{1}'));
    }

    #[test]
    fn control_characters_are_not_emitted_as_unicode() {
        let mut f = testfont::font();
        f.glyphs[4].codepoints = vec!['\u{1}', '\u{FFFE}'];
        let s = svg_font(&f).unwrap();
        assert!(s.contains("<glyph glyph-name=\"uniE000\""));
        assert!(!s.contains("unicode=\"&#1;\""));
    }

    #[test]
    fn font_id_is_a_valid_xml_name() {
        let mut f = testfont::font();
        f.names.family = "9 Lives".into();
        assert_eq!(font_id(&f), "f9Lives-BoldItalic");
        f.names.family = "Ünï".into();
        assert!(font_id(&f).starts_with("_n_") || font_id(&f).starts_with("f"));
    }
}
