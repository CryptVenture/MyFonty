//! Filename-stem -> Unicode mapping rules (docs/GLYPH-NAMING.md).
//!
//! The entry point is [`resolve_stem`]. Everything here is pure (no I/O) and total:
//! malformed, hostile or exotic input yields [`Mapping::Unmapped`], never a panic.

use std::collections::HashSet;

use myfonty_model::GlyphOverride;
use unicode_normalization::UnicodeNormalization;

use crate::{Mapping, agl};

/// Maximum PostScript glyph name length enforced for CFF charsets and the `post` table.
pub const MAX_GLYPH_NAME_LEN: usize = 63;

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub mapping: Mapping,
    /// PostScript glyph name (valid, not yet de-duplicated).
    pub glyph_name: String,
}

/// NFC-normalise a string (macOS hands out NFD file names).
pub fn normalize(s: &str) -> String {
    s.nfc().collect()
}

/// Resolve one file stem (NFC-normalised here, so NFD input is fine) to a mapping + glyph name.
///
/// `over` is the `[glyphs."<stem>"]` entry for this stem, if any (rule 1): its `unicode`
/// forces the mapping and its `name` forces the glyph name. The `ignore` flag is the
/// caller's business.
pub fn resolve_stem(stem: &str, over: Option<&GlyphOverride>) -> Resolved {
    let stem = normalize(stem);
    let mapping = match over.and_then(|o| o.unicode.as_deref()).map(str::trim).filter(|u| !u.is_empty()) {
        Some(spec) => parse_mapping_spec(spec),
        None => resolve_mapping(&stem),
    };
    let forced = over.and_then(|o| o.name.as_deref()).map(str::trim).filter(|n| !n.is_empty()).map(sanitize_glyph_name);
    let glyph_name = forced.unwrap_or_else(|| glyph_name_for_mapping(&mapping, &stem));
    Resolved { mapping, glyph_name }
}

/// Parse a `[glyphs]` `unicode = "..."` value: any stem form (`"U+0067"`, `"g"`, `"f_i"`),
/// or a comma / whitespace separated list of components for a ligature
/// (`"U+0066 U+0069"`, `"f, i"`). Unresolvable specs give [`Mapping::Unmapped`].
pub fn parse_mapping_spec(spec: &str) -> Mapping {
    let spec = normalize(spec.trim());
    match resolve_mapping(&spec) {
        Mapping::Unmapped => {}
        m => return m,
    }
    if spec.contains(|c: char| c == ',' || c.is_whitespace()) {
        let parts: Vec<&str> = spec.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            let chars: Option<Vec<char>> = parts.iter().map(|p| resolve_single(p)).collect();
            if let Some(chars) = chars {
                return Mapping::Ligature(chars);
            }
        }
    }
    Mapping::Unmapped
}

/// Rules 2-10 applied to an already NFC-normalised string.
fn resolve_mapping(s: &str) -> Mapping {
    if is_notdef(s) {
        return Mapping::NotDef;
    }
    if let Some(m) = resolve_base(s) {
        return m;
    }
    resolve_alternate(s).unwrap_or(Mapping::Unmapped)
}

/// Rule 2.
fn is_notdef(s: &str) -> bool {
    s.eq_ignore_ascii_case(".notdef") || s.eq_ignore_ascii_case("notdef")
}

/// Rules 3-9: a single codepoint or a ligature (no alternate suffix).
fn resolve_base(s: &str) -> Option<Mapping> {
    if let Some(c) = resolve_single(s) {
        return Some(Mapping::Codepoint(c));
    }
    // `uniXXXXYYYY` (AGL sequence form): two or more codepoints in one name.
    if let Some(seq) = parse_uni_sequence(s) {
        return Some(Mapping::Ligature(seq));
    }
    // Rule 9.
    if s.contains('_') {
        let parts: Vec<&str> = s.split('_').collect();
        if parts.len() >= 2 {
            let chars: Option<Vec<char>> = parts.iter().map(|p| resolve_single(p)).collect();
            return chars.map(Mapping::Ligature);
        }
    }
    None
}

/// Rule 10: `<base>.<tag>`. The base is the shortest prefix (split at a `.`) that resolves
/// by rules 3-9; the rest must look like a feature/variant tag (`alt`, `ss01`, `sc`, `alt.2`).
fn resolve_alternate(s: &str) -> Option<Mapping> {
    for (i, _) in s.match_indices('.') {
        let (base, tag) = (&s[..i], &s[i + 1..]);
        if base.is_empty() || !is_valid_tag(tag) {
            continue;
        }
        if let Some(m) = resolve_base(base) {
            return Some(Mapping::Alternate { base: Box::new(m), tag: tag.to_string() });
        }
    }
    None
}

fn is_valid_tag(tag: &str) -> bool {
    let mut segs = tag.split('.');
    let Some(first) = segs.next() else {
        return false;
    };
    first.starts_with(|c: char| c.is_ascii_alphabetic())
        && first.bytes().all(|b| b.is_ascii_alphanumeric())
        && segs.all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Codepoints we are willing to encode: no controls, no noncharacters.
/// (Surrogates and values above U+10FFFF are not `char`s at all.)
pub fn is_encodable(c: char) -> bool {
    let u = c as u32;
    !c.is_control() && !(0xFDD0..=0xFDEF).contains(&u) && (u & 0xFFFE) != 0xFFFE
}

fn scalar(cp: u32) -> Option<char> {
    char::from_u32(cp).filter(|c| is_encodable(*c))
}

fn parse_hex(s: &str, min: usize, max: usize) -> Option<u32> {
    if s.len() < min || s.len() > max || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

/// Rules 3, 4, 5, 7, 8: one stem (or ligature component) naming exactly one codepoint.
fn resolve_single(s: &str) -> Option<char> {
    if s.is_empty() {
        return None;
    }
    // Rule 3: U+XXXX[X[X]]
    if let Some(hex) = strip_prefix_ci(s, "u+") {
        return parse_hex(hex, 4, 6).and_then(scalar);
    }
    // Rule 4.
    if let Some(c) = parse_numeric_form(s) {
        return Some(c);
    }
    // Rule 5.
    if let Some(c) = parse_case_keyword(s) {
        return Some(c);
    }
    // Rule 7.
    if let Some(c) = single_char(s) {
        return is_encodable(c).then_some(c);
    }
    // Rule 8.
    agl::lookup_name(s).filter(|c| is_encodable(*c))
}

/// Rule 4: `uniXXXX`, `uXXXX[XX]`, `0xXX..`, `&#xXX..;`, `&#NNN;`.
fn parse_numeric_form(s: &str) -> Option<char> {
    if let Some(hex) = strip_prefix_ci(s, "uni") {
        return parse_hex(hex, 4, 4).and_then(scalar);
    }
    if let Some(hex) = strip_prefix_ci(s, "u") {
        return parse_hex(hex, 4, 6).and_then(scalar);
    }
    if let Some(hex) = strip_prefix_ci(s, "0x") {
        return parse_hex(hex, 1, 6).and_then(scalar);
    }
    if let Some(rest) = s.strip_prefix("&#") {
        let rest = rest.strip_suffix(';').unwrap_or(rest);
        if let Some(hex) = rest.strip_prefix(['x', 'X']) {
            return parse_hex(hex, 1, 6).and_then(scalar);
        }
        if !rest.is_empty() && rest.len() <= 7 && rest.bytes().all(|b| b.is_ascii_digit()) {
            return rest.parse::<u32>().ok().and_then(scalar);
        }
    }
    None
}

/// AGL `uniXXXXYYYY...` (two or more groups of four hex digits) as a sequence.
fn parse_uni_sequence(s: &str) -> Option<Vec<char>> {
    let hex = strip_prefix_ci(s, "uni")?;
    if hex.len() < 8 || hex.len() % 4 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    hex.as_bytes()
        .chunks(4)
        .map(|chunk| {
            let group = std::str::from_utf8(chunk).ok()?;
            parse_hex(group, 4, 4).and_then(scalar)
        })
        .collect()
}

/// Rule 5: `<kw>_<letter>` or `<letter>_<kw>`; separators `_`, `-` or space.
fn parse_case_keyword(s: &str) -> Option<char> {
    let parts: Vec<&str> = s.split(['_', '-', ' ']).collect();
    let [a, b] = parts.as_slice() else {
        return None;
    };
    let (kw, letter) = match (case_keyword(a), case_keyword(b)) {
        (Some(k), None) => (k, *b),
        (None, Some(k)) => (k, *a),
        _ => return None,
    };
    let mut it = letter.chars();
    let (l, None) = (it.next()?, it.next()) else {
        return None;
    };
    if !l.is_alphabetic() {
        return None;
    }
    let mut mapped: Vec<char> = if kw { l.to_uppercase().collect() } else { l.to_lowercase().collect() };
    match (mapped.pop(), mapped.is_empty()) {
        (Some(c), true) => is_encodable(c).then_some(c),
        _ => None,
    }
}

/// `Some(true)` = upper-case keyword, `Some(false)` = lower-case keyword.
fn case_keyword(w: &str) -> Option<bool> {
    const UPPER: [&str; 3] = ["upper", "uppercase", "capital"];
    const LOWER: [&str; 3] = ["lower", "lowercase", "small"];
    if w.eq_ignore_ascii_case("cap") || UPPER.iter().any(|k| w.eq_ignore_ascii_case(k)) {
        Some(true)
    } else if LOWER.iter().any(|k| w.eq_ignore_ascii_case(k)) {
        Some(false)
    } else {
        None
    }
}

/// Rule 7: a single scalar, optionally followed by a variation selector (`❤️` -> `❤`).
fn single_char(s: &str) -> Option<char> {
    let mut it = s.chars();
    let c = it.next()?;
    match it.next() {
        None => Some(c),
        Some('\u{FE0E}' | '\u{FE0F}') if it.next().is_none() => Some(c),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------
// Glyph names
// ---------------------------------------------------------------------------------------

/// PostScript glyph name for a codepoint: AGL name, else `uniXXXX` (BMP) / `uXXXXX[X]`.
pub fn glyph_name_for_codepoint(c: char) -> String {
    if let Some(n) = agl::name_for(c) {
        return n.to_string();
    }
    let u = c as u32;
    if u <= 0xFFFF { format!("uni{u:04X}") } else { format!("u{u:04X}") }
}

/// Glyph name for a mapping. `stem` is only used for [`Mapping::Unmapped`].
pub fn glyph_name_for_mapping(mapping: &Mapping, stem: &str) -> String {
    let raw = match mapping {
        Mapping::NotDef => return ".notdef".to_string(),
        Mapping::Codepoint(c) => glyph_name_for_codepoint(*c),
        Mapping::Ligature(cs) => cs.iter().map(|c| glyph_name_for_codepoint(*c)).collect::<Vec<_>>().join("_"),
        Mapping::Alternate { base, tag } => {
            format!("{}.{}", glyph_name_for_mapping(base, stem), tag)
        }
        Mapping::Unmapped => stem.to_string(),
    };
    sanitize_glyph_name(&raw)
}

/// Force an arbitrary string into a valid PostScript glyph name: only `[A-Za-z0-9._]`,
/// at most 63 characters, not starting with a digit, never empty. Non-ASCII characters
/// become `uXXXX` tokens so distinct names stay distinct; other invalid characters
/// become `_` (runs collapse). `.notdef` is kept as is; other leading dots are removed.
pub fn sanitize_glyph_name(raw: &str) -> String {
    if raw == ".notdef" {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len().min(MAX_GLYPH_NAME_LEN + 8));
    let mut last_replaced = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            out.push(c);
            last_replaced = false;
        } else if c.is_ascii() {
            if !last_replaced {
                out.push('_');
            }
            last_replaced = true;
        } else {
            out.push_str(&format!("u{:04X}", c as u32));
            last_replaced = false;
        }
        if out.len() > MAX_GLYPH_NAME_LEN + 8 {
            break;
        }
    }
    let mut out = out.trim_start_matches('.').to_string();
    if out.is_empty() {
        out.push_str("glyph");
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out.truncate(MAX_GLYPH_NAME_LEN);
    out
}

/// True if `name` already satisfies the glyph-name constraints (see [`sanitize_glyph_name`]).
pub fn is_valid_glyph_name(name: &str) -> bool {
    name == ".notdef"
        || (!name.is_empty()
            && name.len() <= MAX_GLYPH_NAME_LEN
            && !name.starts_with(|c: char| c.is_ascii_digit() || c == '.')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_'))
}

/// Make glyph names unique in place. The first holder of a name keeps it; later duplicates
/// get a `.1`, `.2`, ... suffix (the base is shortened to stay within 63 characters, and a
/// suffix never collides with another name in the slice). Returns the indices renamed.
pub fn unique_glyph_names(names: &mut [String]) -> Vec<usize> {
    let mut taken: HashSet<String> = names.iter().cloned().collect();
    let mut seen: HashSet<String> = HashSet::with_capacity(names.len());
    let mut renamed = Vec::new();
    for (i, name) in names.iter_mut().enumerate() {
        if seen.insert(name.clone()) {
            continue;
        }
        let mut n = 1usize;
        let fresh = loop {
            let suffix = format!(".{n}");
            let mut base = name.clone();
            base.truncate(MAX_GLYPH_NAME_LEN.saturating_sub(suffix.len()));
            let candidate = format!("{base}{suffix}");
            if !taken.contains(&candidate) {
                break candidate;
            }
            n += 1;
        };
        taken.insert(fresh.clone());
        seen.insert(fresh.clone());
        *name = fresh;
        renamed.push(i);
    }
    renamed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cp(c: char) -> Mapping {
        Mapping::Codepoint(c)
    }
    fn lig(s: &str) -> Mapping {
        Mapping::Ligature(s.chars().collect())
    }
    fn alt(base: Mapping, tag: &str) -> Mapping {
        Mapping::Alternate { base: Box::new(base), tag: tag.into() }
    }
    fn map(stem: &str) -> Mapping {
        resolve_stem(stem, None).mapping
    }
    fn name(stem: &str) -> String {
        resolve_stem(stem, None).glyph_name
    }

    #[test]
    fn rule_2_notdef() {
        for s in [".notdef", "notdef", ".NOTDEF", "NotDef"] {
            assert_eq!(map(s), Mapping::NotDef, "{s}");
            assert_eq!(name(s), ".notdef");
        }
    }

    #[test]
    fn rule_3_unicode_prefix() {
        let cases = [
            ("U+0041", 'A'),
            ("u+0041", 'A'),
            ("U+00e9", '\u{E9}'),
            ("U+1F600", '\u{1F600}'),
            ("u+1f600", '\u{1F600}'),
            ("U+10FFFD", '\u{10FFFD}'),
            ("U+0022", '"'),
            ("U+002F", '/'),
            ("U+005C", '\\'),
        ];
        for (s, c) in cases {
            assert_eq!(map(s), cp(c), "{s}");
        }
    }

    #[test]
    fn rule_3_rejects_bad_scalars() {
        for s in [
            "U+D800", "U+DFFF", "U+110000", "U+FFFFFF", "U+0000", "U+0007", "U+001F", "U+007F", "U+0085", "U+FFFE",
            "U+FFFF", "U+FDD0", "U+1FFFE", "U+10FFFF", "U+41", "U+GGGG", "U+", "U+ 041",
        ] {
            assert_eq!(map(s), Mapping::Unmapped, "{s}");
        }
        // 5 digits are legal (rule 3 allows 4-6): U+00041 is U+0041.
        assert_eq!(map("U+00041"), cp('A'));
    }

    #[test]
    fn rule_4_numeric_forms() {
        let cases = [
            ("uni0041", 'A'),
            ("UNI0041", 'A'),
            ("uni00E9", '\u{E9}'),
            ("u0041", 'A'),
            ("u1F600", '\u{1F600}'),
            ("u1f600", '\u{1F600}'),
            ("u10FFFD", '\u{10FFFD}'),
            ("0x41", 'A'),
            ("0X41", 'A'),
            ("0x1F600", '\u{1F600}'),
            ("&#x41;", 'A'),
            ("&#X41;", 'A'),
            ("&#x41", 'A'),
            ("&#65;", 'A'),
            ("&#128512;", '\u{1F600}'),
            ("uni00A0", '\u{A0}'),
        ];
        for (s, c) in cases {
            assert_eq!(map(s), cp(c), "{s}");
        }
    }

    #[test]
    fn rule_4_rejects_bad_scalars() {
        for s in [
            "uniD800",
            "uni0000",
            "uni001F",
            "uniFFFF",
            "uD800",
            "u110000",
            "0xD800",
            "0x0",
            "0x7",
            "&#xD800;",
            "&#0;",
            "&#55296;",
            "&#1114112;",
            "&#;",
            "&#x;",
            "u12",
            "uni12",
            "0x",
            "0x110000",
        ] {
            assert_eq!(map(s), Mapping::Unmapped, "{s}");
        }
    }

    #[test]
    fn rule_4_uni_sequence_is_ligature() {
        assert_eq!(map("uni00660069"), lig("fi"));
        assert_eq!(map("uni006600660069"), lig("ffi"));
        assert_eq!(name("uni00660069"), "f_i");
        assert_eq!(map("uni0066D800"), Mapping::Unmapped);
        assert_eq!(map("uni006600"), Mapping::Unmapped);
    }

    #[test]
    fn rule_5_case_keywords() {
        let cases = [
            ("upper_u", 'U'),
            ("u_lower", 'u'),
            ("capital-U", 'U'),
            ("capital-u", 'U'),
            ("lower_u", 'u'),
            ("lowercase_A", 'a'),
            ("uppercase a", 'A'),
            ("cap_g", 'G'),
            ("small_G", 'g'),
            ("Upper_u", 'U'),
            ("g-lower", 'g'),
            ("a UPPER", 'A'),
            ("lower_\u{C9}", '\u{E9}'),
            ("upper_\u{E9}", '\u{C9}'),
        ];
        for (s, c) in cases {
            assert_eq!(map(s), cp(c), "{s}");
        }
        assert_eq!(name("upper_u"), "U");
        assert_eq!(name("u_lower"), "u");
    }

    #[test]
    fn rule_5_negative_cases() {
        // not exactly two parts, two keywords, non-letters, multi-char expansion
        for s in ["upper", "upper_ab", "upper_lower", "upper_1", "upper_u_x", "upper__u", "lower_\u{DF}x"] {
            let m = map(s);
            assert!(!matches!(m, Mapping::Codepoint(_)), "{s} -> {m:?}");
        }
        // sharp s upper-cases to two chars: not a single codepoint
        assert_eq!(map("upper_\u{DF}"), Mapping::Unmapped);
        // `lower_\u{DF}` is fine
        assert_eq!(map("lower_\u{DF}"), cp('\u{DF}'));
    }

    #[test]
    fn rule_6_suffix_dash_not_supported() {
        // `a-` (doubled-letter / dash suffix) is not a case marker.
        assert_eq!(map("a-"), Mapping::Unmapped);
        assert_eq!(map("A-"), Mapping::Unmapped);
        assert_eq!(map("-a"), Mapping::Unmapped);
    }

    #[test]
    fn rule_7_single_scalar() {
        let cases = [
            ('A', "A"),
            ('a', "a"),
            ('7', "seven"),
            ('\u{20AC}', "Euro"),
            ('\u{1F600}', "u1F600"),
            ('_', "underscore"),
            ('-', "hyphen"),
            (' ', "space"),
            ('.', "period"),
            ('&', "ampersand"),
            ('\u{E9}', "eacute"),
            ('\u{4E2D}', "uni4E2D"),
        ];
        for (c, n) in cases {
            let s = c.to_string();
            assert_eq!(map(&s), cp(c), "{s}");
            assert_eq!(name(&s), n);
        }
    }

    #[test]
    fn rule_7_variation_selector_is_dropped() {
        assert_eq!(map("\u{2764}\u{FE0F}"), cp('\u{2764}'));
        assert_eq!(map("\u{2764}\u{FE0E}"), cp('\u{2764}'));
        assert_eq!(map("A\u{FE0F}\u{FE0F}"), Mapping::Unmapped);
    }

    #[test]
    fn rule_7_rejects_controls_and_noncharacters() {
        for c in ['\u{0}', '\u{7}', '\t', '\n', '\u{7F}', '\u{85}', '\u{FFFE}', '\u{FFFF}', '\u{FDD0}', '\u{10FFFF}'] {
            assert_eq!(map(&c.to_string()), Mapping::Unmapped, "{:?}", c);
        }
    }

    #[test]
    fn nfd_input_is_normalised() {
        // "e" + COMBINING ACUTE (macOS NFD) -> U+00E9
        assert_eq!(map("e\u{301}"), cp('\u{E9}'));
        assert_eq!(name("e\u{301}"), "eacute");
        // "A" + COMBINING RING ABOVE -> U+00C5
        assert_eq!(map("A\u{30A}"), cp('\u{C5}'));
        // NFD component inside a ligature
        assert_eq!(map("e\u{301}_f"), lig("\u{E9}f"));
        // NFD letter in a case keyword form
        assert_eq!(map("upper_e\u{301}"), cp('\u{C9}'));
        // Hangul syllable decomposed
        assert_eq!(map("\u{1112}\u{1161}\u{11AB}"), cp('\u{D55C}'));
    }

    #[test]
    fn rule_8_agl_names() {
        let cases = [
            ("space", ' '),
            ("Aacute", '\u{C1}'),
            ("aacute", '\u{E1}'),
            ("period", '.'),
            ("ampersand", '&'),
            ("Euro", '\u{20AC}'),
            ("nbspace", '\u{A0}'),
            ("germandbls", '\u{DF}'),
            ("fi", '\u{FB01}'),
            ("copyright", '\u{A9}'),
            ("zero", '0'),
        ];
        for (s, c) in cases {
            assert_eq!(map(s), cp(c), "{s}");
        }
        assert_eq!(map("Space"), Mapping::Unmapped);
        assert_eq!(map("notaname"), Mapping::Unmapped);
    }

    #[test]
    fn rule_9_ligatures() {
        assert_eq!(map("f_i"), lig("fi"));
        assert_eq!(map("f_f_l"), lig("ffl"));
        assert_eq!(map("U+0066_U+0069"), lig("fi"));
        assert_eq!(map("f_U+0069"), lig("fi"));
        assert_eq!(map("uni0066_i"), lig("fi"));
        assert_eq!(map("A_Aacute"), lig("A\u{C1}"));
        assert_eq!(map("T_h"), lig("Th"));
        assert_eq!(name("f_i"), "f_i");
        assert_eq!(name("U+0066_U+0069"), "f_i");
        assert_eq!(name("f_f_l"), "f_f_l");
        assert_eq!(name("T_\u{20AC}"), "T_Euro");
        // underscore itself, and underscore as a ligature component
        assert_eq!(map("_"), cp('_'));
        assert_eq!(map("U+005F_a"), lig("_a"));
        // malformed
        for s in ["f_", "_f", "f__i", "__", "f_ii", "f_U+D800", "f_\u{7}"] {
            assert_eq!(map(s), Mapping::Unmapped, "{s}");
        }
    }

    #[test]
    fn rule_10_alternates() {
        assert_eq!(map("a.alt"), alt(cp('a'), "alt"));
        assert_eq!(map("g.ss01"), alt(cp('g'), "ss01"));
        assert_eq!(map("a.sc"), alt(cp('a'), "sc"));
        assert_eq!(map("U+0061.alt"), alt(cp('a'), "alt"));
        assert_eq!(map("f_i.alt"), alt(lig("fi"), "alt"));
        assert_eq!(map("Aacute.salt"), alt(cp('\u{C1}'), "salt"));
        assert_eq!(map("a.alt.2"), alt(cp('a'), "alt.2"));
        assert_eq!(map("..alt"), alt(cp('.'), "alt"));
        assert_eq!(name("a.alt"), "a.alt");
        assert_eq!(name("g.ss01"), "g.ss01");
        assert_eq!(name("U+0061.alt"), "a.alt");
        assert_eq!(name("f_i.alt"), "f_i.alt");
        assert_eq!(name("\u{20AC}.alt"), "Euro.alt");
        // bad tags / bases
        for s in ["1.5", "a.", "a..b", "a.1", "a.-x", "a.x y", "zzzz.alt", ".alt", "..", "a.\u{E9}"] {
            assert_eq!(map(s), Mapping::Unmapped, "{s}");
        }
    }

    #[test]
    fn unmapped_names_are_valid_postscript() {
        assert_eq!(name("logo"), "logo");
        assert_eq!(name("my logo"), "my_logo");
        assert_eq!(name("3d-icon"), "_3d_icon");
        assert_eq!(name("\u{65E5}\u{672C}"), "u65E5u672C");
        assert_eq!(name("\u{1F600}x"), "u1F600x");
        let long = "x".repeat(200);
        for s in ["logo", "my logo", "3d", "..x", "  ", "a/b", "\u{65E5}", long.as_str()] {
            let n = name(s);
            assert!(is_valid_glyph_name(&n), "{s:?} -> {n:?}");
        }
        assert_eq!(map("logo"), Mapping::Unmapped);
    }

    #[test]
    fn long_names_are_truncated() {
        let long = "a".repeat(100);
        assert_eq!(name(&long).len(), 63);
        let lig_stem = vec!["Aacute"; 30].join("_");
        assert!(matches!(map(&lig_stem), Mapping::Ligature(_)));
        assert!(name(&lig_stem).len() <= 63);
        assert!(is_valid_glyph_name(&name(&lig_stem)));
    }

    #[test]
    fn rule_1_overrides() {
        let o = GlyphOverride { unicode: Some("U+0067".into()), ..Default::default() };
        assert_eq!(resolve_stem("something-else", Some(&o)).mapping, cp('g'));
        assert_eq!(resolve_stem("something-else", Some(&o)).glyph_name, "g");

        let o = GlyphOverride { unicode: Some("g".into()), name: Some("g.custom".into()), ..Default::default() };
        let r = resolve_stem("logo", Some(&o));
        assert_eq!((r.mapping, r.glyph_name.as_str()), (cp('g'), "g.custom"));

        let o = GlyphOverride { unicode: Some("f_i".into()), ..Default::default() };
        assert_eq!(resolve_stem("x", Some(&o)).mapping, lig("fi"));
        let o = GlyphOverride { unicode: Some("U+0066 U+0069".into()), ..Default::default() };
        assert_eq!(resolve_stem("x", Some(&o)).mapping, lig("fi"));
        let o = GlyphOverride { unicode: Some("f, i, l".into()), ..Default::default() };
        assert_eq!(resolve_stem("x", Some(&o)).mapping, lig("fil"));
        let o = GlyphOverride { unicode: Some("a.alt".into()), ..Default::default() };
        assert_eq!(resolve_stem("x", Some(&o)).mapping, alt(cp('a'), "alt"));
        let o = GlyphOverride { unicode: Some(".notdef".into()), ..Default::default() };
        assert_eq!(resolve_stem("x", Some(&o)).mapping, Mapping::NotDef);

        // name only: mapping still from the stem
        let o = GlyphOverride { name: Some("my glyph!".into()), ..Default::default() };
        let r = resolve_stem("U+0041", Some(&o));
        assert_eq!((r.mapping, r.glyph_name.as_str()), (cp('A'), "my_glyph_"));

        // unusable unicode override -> unmapped (does not fall back to the stem)
        let o = GlyphOverride { unicode: Some("U+D800".into()), ..Default::default() };
        assert_eq!(resolve_stem("A", Some(&o)).mapping, Mapping::Unmapped);

        // empty override strings are ignored
        let o = GlyphOverride { unicode: Some("  ".into()), name: Some(String::new()), ..Default::default() };
        let r = resolve_stem("A", Some(&o));
        assert_eq!((r.mapping, r.glyph_name.as_str()), (cp('A'), "A"));
    }

    #[test]
    fn real_world_sample_stems() {
        let cases = [
            ("0", cp('0'), "zero"),
            ("_", cp('_'), "underscore"),
            ("-", cp('-'), "hyphen"),
            ("\u{20AC}", cp('\u{20AC}'), "Euro"),
            ("\u{A3}", cp('\u{A3}'), "sterling"),
            ("\u{A9}", cp('\u{A9}'), "copyright"),
            ("\u{2122}", cp('\u{2122}'), "trademark"),
            ("U+0041", cp('A'), "A"),
            ("U+007C", cp('|'), "bar"),
            ("%", cp('%'), "percent"),
            ("#", cp('#'), "numbersign"),
            ("`", cp('`'), "grave"),
            ("'", cp('\''), "quotesingle"),
        ];
        for (s, m, n) in cases {
            assert_eq!(map(s), m, "{s}");
            assert_eq!(name(s), n, "{s}");
        }
    }

    #[test]
    fn never_panics_on_odd_input() {
        let nasty = [
            "",
            " ",
            "\0",
            "U+",
            "u",
            "uni",
            "&#",
            "&#x",
            "0x",
            "_",
            "__",
            ".",
            "..",
            "...",
            "\u{FE0F}",
            "\u{301}",
            "\u{202E}a",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "é_é_é",
            "U+\u{FF14}\u{FF11}",
            "\u{FF55}\u{FF4E}\u{FF49}0041",
        ];
        for s in nasty {
            let r = resolve_stem(s, None);
            assert!(is_valid_glyph_name(&r.glyph_name), "{s:?} -> {:?}", r.glyph_name);
        }
        // multi-byte chars straddling the prefix length must not panic on slicing
        for s in ["\u{20AC}\u{20AC}\u{20AC}", "u\u{20AC}", "\u{20AC}x41", "\u{20AC}+0041", "&\u{20AC}"] {
            let _ = resolve_stem(s, None);
        }
    }

    #[test]
    fn unique_names_basic() {
        let mut v: Vec<String> = ["a", "b", "a", "a", "b.1", "b"].iter().map(|s| s.to_string()).collect();
        let renamed = unique_glyph_names(&mut v);
        assert_eq!(v, ["a", "b", "a.1", "a.2", "b.1", "b.2"]);
        assert_eq!(renamed, vec![2, 3, 5]);
        let set: HashSet<_> = v.iter().collect();
        assert_eq!(set.len(), v.len());
    }

    #[test]
    fn unique_names_respect_length_limit() {
        let long = "x".repeat(63);
        let mut v = vec![long.clone(), long.clone(), long];
        unique_glyph_names(&mut v);
        assert!(v.iter().all(|n| n.len() <= 63));
        assert_eq!(v.iter().collect::<HashSet<_>>().len(), 3);
        assert!(v[1].ends_with(".1") && v[2].ends_with(".2"));
    }

    #[test]
    fn unique_names_empty() {
        let mut v: Vec<String> = Vec::new();
        assert!(unique_glyph_names(&mut v).is_empty());
    }

    #[test]
    fn codepoint_glyph_names() {
        assert_eq!(glyph_name_for_codepoint('A'), "A");
        assert_eq!(glyph_name_for_codepoint('\u{E000}'), "uniE000");
        assert_eq!(glyph_name_for_codepoint('\u{1F600}'), "u1F600");
        assert_eq!(glyph_name_for_codepoint('\u{10FFFD}'), "u10FFFD");
        assert_eq!(glyph_name_for_codepoint('\u{A0}'), "nbspace");
    }

    #[test]
    fn valid_name_checker() {
        assert!(is_valid_glyph_name(".notdef"));
        assert!(is_valid_glyph_name("a.alt"));
        assert!(is_valid_glyph_name("_x"));
        assert!(!is_valid_glyph_name(""));
        assert!(!is_valid_glyph_name("1a"));
        assert!(!is_valid_glyph_name(".x"));
        assert!(!is_valid_glyph_name("a b"));
        assert!(!is_valid_glyph_name(&"a".repeat(64)));
    }
}
