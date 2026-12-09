//! Tables shared by the TrueType and CFF writers, plus the sfnt container.
//!
//! [`common_tables`] builds `head hhea hmtx cmap name OS/2 post` (+ `GSUB`, `GPOS`, `kern`) once for both
//! flavours; `truetype.rs` adds `glyf loca maxp gasp prep`, `opentype.rs` adds `CFF ` and
//! `maxp` ([`maxp_cff`]). [`assemble`] writes the final byte stream.
//!
//! Everything is a pure function of the [`Font`]: no clock, no I/O, so output is reproducible.
//!
//! ## `head.indexToLocFormat`
//!
//! `common_tables` always writes `indexToLocFormat = 0`. The TrueType writer knows the real
//! format only after `loca` is built, so it patches the finished table with
//! [`set_loca_format`] before calling [`assemble`].

use std::collections::{BTreeMap, BTreeSet};

use myfonty_model::{Error, Font, Result};
use read_fonts::tables::name::MacRomanMapping;
use write_fonts::{
    dump_table,
    tables::{
        cmap::Cmap,
        head::{Flags as HeadFlags, Head, MacStyle},
        hhea::Hhea,
        hmtx::{Hmtx, LongMetric},
        name::{Name, NameRecord},
        os2::{Os2, SelectionFlags},
        post::Post,
    },
    types::{FWord, Fixed, GlyphId, LongDateTime, NameId, Tag, UfWord},
};

use crate::gpos::build_kerning;
use crate::os2_data::{CODE_PAGES, UNICODE_RANGES};

/// Outline flavour of the sfnt being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `glyf` outlines, sfnt version `0x00010000`.
    TrueType,
    /// `CFF ` outlines, sfnt version `OTTO`.
    Cff,
}

/// A finished table: its tag and its (unpadded) bytes.
pub type Table = ([u8; 4], Vec<u8>);

/// Seconds between the `LONGDATETIME` epoch (1904-01-01) and the Unix epoch.
const MAC_EPOCH_OFFSET: i64 = 2_082_844_800;
/// `head.checkSumAdjustment` magic.
const CHECKSUM_MAGIC: u32 = 0xB1B0_AFBA;
/// Offset of `checkSumAdjustment` inside `head`.
const HEAD_ADJUSTMENT_OFFSET: usize = 8;
/// Offset of `indexToLocFormat` inside `head`.
const HEAD_LOCA_FORMAT_OFFSET: usize = 50;

fn build_err(msg: impl Into<String>) -> Error {
    Error::Build(msg.into())
}

// ---------------------------------------------------------------------------------------------
// Glyph bounds
// ---------------------------------------------------------------------------------------------

/// Integer glyph bounding box in font units (`xMin yMin xMax yMax`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphBounds {
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
}

impl GlyphBounds {
    pub fn union(self, o: GlyphBounds) -> GlyphBounds {
        GlyphBounds {
            x_min: self.x_min.min(o.x_min),
            y_min: self.y_min.min(o.y_min),
            x_max: self.x_max.max(o.x_max),
            y_max: self.y_max.max(o.y_max),
        }
    }
}

fn has_ink(path: &kurbo::BezPath) -> bool {
    path.elements().iter().any(|e| !matches!(e, kurbo::PathEl::MoveTo(_) | kurbo::PathEl::ClosePath))
}

fn to_i16(v: f64, what: &str, glyph: &str) -> Result<i16> {
    if v.is_finite() && (-32768.0..=32767.0).contains(&v) {
        Ok(v as i16)
    } else {
        Err(build_err(format!("glyph `{glyph}`: {what} {v} is outside the 16-bit font coordinate range")))
    }
}

/// The outline as the CFF writer encodes it: absolute points rounded to integers, quadratics
/// raised exactly to cubics first. Its tight box is what a rasterizer actually sees.
fn cff_rounded(path: &kurbo::BezPath) -> kurbo::BezPath {
    use kurbo::{PathEl, Point};
    let r = |p: Point| Point::new(p.x.round(), p.y.round());
    let mut out = kurbo::BezPath::new();
    let (mut start, mut cur) = (Point::ZERO, Point::ZERO);
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                out.move_to(r(p));
                start = p;
                cur = p;
            }
            PathEl::LineTo(p) => {
                out.line_to(r(p));
                cur = p;
            }
            PathEl::QuadTo(c, p) => {
                let c1 = cur + (c - cur) * (2.0 / 3.0);
                let c2 = p + (c - p) * (2.0 / 3.0);
                out.curve_to(r(c1), r(c2), r(p));
                cur = p;
            }
            PathEl::CurveTo(c1, c2, p) => {
                out.curve_to(r(c1), r(c2), r(p));
                cur = p;
            }
            PathEl::ClosePath => {
                out.close_path();
                cur = start;
            }
        }
    }
    out
}

/// Tight integer bounds of every glyph outline (`None` = no outline), rounded *outwards*.
///
/// The box is computed on the integer-rounded outline (see `cff_rounded`), not on the raw
/// input, so it still encloses the glyph after the CFF writer rounds its control points
/// (otherwise a curve extremum can poke up to a unit outside the font bounding box).
/// The TrueType writer passes the control boxes of the glyphs it emitted to
/// [`common_tables_with_bounds`] instead.
pub fn outline_bounds(font: &Font) -> Result<Vec<Option<GlyphBounds>>> {
    use kurbo::Shape;
    font.glyphs
        .iter()
        .map(|g| {
            if !has_ink(&g.outline) {
                return Ok(None);
            }
            let b = cff_rounded(&g.outline).bounding_box();
            // Tiny epsilon so float noise (100.0000001) does not widen the box by a whole unit.
            let (x0, y0) = ((b.x0 + 1e-6).floor(), (b.y0 + 1e-6).floor());
            let (x1, y1) = ((b.x1 - 1e-6).ceil(), (b.y1 - 1e-6).ceil());
            Ok(Some(GlyphBounds {
                x_min: to_i16(x0, "xMin", &g.name)?,
                y_min: to_i16(y0, "yMin", &g.name)?,
                x_max: to_i16(x1, "xMax", &g.name)?,
                y_max: to_i16(y1, "yMax", &g.name)?,
            }))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------------------------

/// Names and style flags derived from `Font::names` / `Font::style`.
///
/// Style linking follows the OpenType RIBBI convention: when the style is one of Regular,
/// Italic, Bold, Bold Italic, name IDs 1/2 carry family/style directly and 16/17 are omitted.
/// Otherwise (`Semibold Italic`, `Light`, ...) ID 1 is `Family Light`, ID 2 is `Regular` or
/// `Italic`, and IDs 16/17 hold the real family and style.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedNames {
    /// Name ID 1 (legacy family).
    pub family: String,
    /// Name ID 2: `Regular`, `Italic`, `Bold` or `Bold Italic`.
    pub subfamily: String,
    /// Name ID 16, only when it differs from ID 1.
    pub typographic_family: Option<String>,
    /// Name ID 17, only when it differs from ID 2.
    pub typographic_subfamily: Option<String>,
    /// Name ID 4.
    pub full_name: String,
    /// Name ID 6: <= 63 printable ASCII characters, no spaces or delimiters.
    pub postscript_name: String,
    /// Name ID 3.
    pub unique_id: String,
    /// Name ID 5 (`Version 1.000`).
    pub version_string: String,
    /// `head.fontRevision`.
    pub revision: f64,
    /// Style-linked bold (OS/2 `fsSelection` bit 5, `head.macStyle` bit 0).
    pub bold: bool,
    pub italic: bool,
    /// True when the style name carries an "Oblique" token.
    pub oblique: bool,
    /// 4 printable ASCII characters (`achVendID`).
    pub vendor_id: [u8; 4],
}

pub(crate) fn sanitize_ps_name(s: &str) -> String {
    let cleaned: String = s.chars().filter(|c| c.is_ascii_graphic() && !"[](){}<>/%".contains(*c)).take(63).collect();
    if cleaned.is_empty() { "Font".into() } else { cleaned }
}

fn vendor_tag(raw: &str) -> [u8; 4] {
    let mut out = [b' '; 4];
    let trimmed: Vec<u8> = raw.bytes().filter(|b| (0x20..=0x7E).contains(b)).take(4).collect();
    if trimmed.iter().all(|b| *b == b' ') {
        return *b"NONE";
    }
    out[..trimmed.len()].copy_from_slice(&trimmed);
    out
}

fn parse_revision(version: &str) -> f64 {
    let v = version.trim();
    let v = v.strip_prefix("Version").map(str::trim).unwrap_or(v);
    let num: String = v.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    // Keep only "digits.digits" (a second dot ends the number).
    let mut seen_dot = false;
    let num: String = num
        .chars()
        .take_while(|c| {
            if *c == '.' {
                let first = !seen_dot;
                seen_dot = true;
                first
            } else {
                true
            }
        })
        .collect();
    num.parse::<f64>().ok().filter(|r| r.is_finite() && *r < 32768.0).unwrap_or(1.0)
}

/// Derive every name-table string. Pure; used by `common_tables` and by the CFF writer.
pub fn resolve_names(font: &Font) -> ResolvedNames {
    resolve_names_as(font, None)
}

/// [`resolve_names`] with the style name given (the variable font names its default instance, not
/// the style derived from `style.weight`, which only knows Regular and Bold).
pub(crate) fn resolve_names_as(font: &Font, style: Option<&str>) -> ResolvedNames {
    let family = {
        let f = font.names.family.trim();
        if f.is_empty() { "MyFont".to_string() } else { f.to_string() }
    };
    let style_raw = {
        let s = style.map_or_else(|| font.subfamily(), str::to_string);
        let s = s.trim();
        if s.is_empty() { "Regular".to_string() } else { s.to_string() }
    };

    let mut italic_token = false;
    let mut oblique = false;
    let mut remainder: Vec<&str> = Vec::new();
    for tok in style_raw.split_whitespace() {
        match tok.to_ascii_lowercase().as_str() {
            "italic" => italic_token = true,
            "oblique" => {
                italic_token = true;
                oblique = true;
            }
            "regular" | "normal" | "roman" | "book" => {}
            _ => remainder.push(tok),
        }
    }
    let italic = font.style.italic || italic_token;
    let bold = remainder.len() == 1 && remainder[0].eq_ignore_ascii_case("bold");
    let ribbi = remainder.is_empty() || bold;

    let (legacy_family, legacy_sub, typo_family, typo_sub) = if ribbi {
        let sub = match (bold, italic) {
            (false, false) => "Regular",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (true, true) => "Bold Italic",
        };
        (family.clone(), sub.to_string(), None, None)
    } else {
        let rem = remainder.join(" ");
        let sub = if italic { "Italic" } else { "Regular" };
        // The typographic subfamily keeps the user's wording ("Semibold Italic", "Light Oblique").
        let typo = if italic && !italic_token { format!("{rem} Italic") } else { style_raw.clone() };
        (format!("{family} {rem}"), sub.to_string(), Some(family.clone()), Some(typo))
    };
    let bold = bold && ribbi;

    let full_family = typo_family.as_deref().unwrap_or(&family);
    let full_style = typo_sub.as_deref().unwrap_or(&legacy_sub);
    let full_name = font
        .names
        .full_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{full_family} {full_style}"));

    let postscript_name = match font.names.postscript_name.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => sanitize_ps_name(p),
        _ => {
            let fam: String = full_family.split_whitespace().collect();
            let sty: String = full_style.split_whitespace().collect();
            sanitize_ps_name(&format!("{fam}-{sty}"))
        }
    };

    let vendor_id = vendor_tag(&font.names.vendor_id);
    let vendor = String::from_utf8_lossy(&vendor_id).trim_end().to_string();
    let version_raw = {
        let v = font.names.version.trim();
        let v = v.strip_prefix("Version").map(str::trim).unwrap_or(v);
        if v.is_empty() { "1.000".to_string() } else { v.to_string() }
    };
    let version_string = format!("Version {version_raw}");
    let unique_id = format!("{version_raw};{vendor};{postscript_name}");

    ResolvedNames {
        family: legacy_family,
        subfamily: legacy_sub,
        typographic_family: typo_family,
        typographic_subfamily: typo_sub,
        full_name,
        postscript_name,
        unique_id,
        version_string,
        revision: parse_revision(&version_raw),
        bold,
        italic,
        oblique,
        vendor_id,
    }
}

/// Replace characters MacRoman cannot encode so the legacy (1,0,0) records stay complete.
fn mac_safe(s: &str) -> String {
    s.chars().map(|c| if MacRomanMapping.encode(c).is_some() { c } else { '?' }).collect()
}

fn build_name(font: &Font, rn: &ResolvedNames, extra: &[(u16, String)]) -> Result<Vec<u8>> {
    let n = &font.names;
    let mut entries: Vec<(u16, String)> = vec![
        (1, rn.family.clone()),
        (2, rn.subfamily.clone()),
        (3, rn.unique_id.clone()),
        (4, rn.full_name.clone()),
        (5, rn.version_string.clone()),
        (6, rn.postscript_name.clone()),
    ];
    let optional = [
        (0u16, &n.copyright),
        (7, &n.trademark),
        (8, &n.manufacturer),
        (9, &n.designer),
        (10, &n.description),
        (11, &n.vendor_url),
        (12, &n.designer_url),
        (13, &n.license),
        (14, &n.license_url),
    ];
    for (id, s) in optional {
        let s = s.trim();
        if !s.is_empty() {
            entries.push((id, s.to_string()));
        }
    }
    if let Some(f) = &rn.typographic_family {
        entries.push((16, f.clone()));
    }
    if let Some(s) = &rn.typographic_subfamily {
        entries.push((17, s.clone()));
    }
    entries.extend(extra.iter().cloned());

    let mut records = Vec::with_capacity(entries.len() * 2);
    for (id, s) in &entries {
        records.push(NameRecord::new(3, 1, 0x409, NameId::new(*id), s.clone().into()));
        records.push(NameRecord::new(1, 0, 0, NameId::new(*id), mac_safe(s).into()));
    }
    records.sort();
    dump_table(&Name::new(records)).map_err(|e| build_err(format!("name table: {e}")))
}

// ---------------------------------------------------------------------------------------------
// OS/2 helpers
// ---------------------------------------------------------------------------------------------

/// `ulUnicodeRange1..4` for a sorted code point list: a bit is set when any code point falls in
/// the block (the fontTools / fontmake convention). Bit 57 means "any non-BMP character".
fn unicode_range_bits(cps: &[u32]) -> [u32; 4] {
    let mut out = [0u32; 4];
    let mut set = |bit: u8| out[(bit / 32) as usize] |= 1 << (bit % 32);
    for &(bit, lo, hi) in UNICODE_RANGES {
        // cps is sorted: first code point >= lo, then check <= hi.
        let i = cps.partition_point(|&c| c < lo);
        if cps.get(i).is_some_and(|&c| c <= hi) {
            set(bit);
        }
    }
    if cps.iter().any(|&c| c > 0xFFFF) {
        set(57);
    }
    out
}

fn covers(cps: &[u32], lo: u32, hi: u32) -> bool {
    let i = cps.partition_point(|&c| c < lo);
    let n = (hi - lo + 1) as usize;
    cps.get(i..i + n).is_some_and(|s| s.last() == Some(&hi))
}

/// `ulCodePageRange1..2`. A legacy code page bit is set when the cmap covers the page's whole
/// non-ASCII repertoire. Bit 0 (Latin 1) is also set for fonts that simply cover `0-9A-Za-z`,
/// since an ASCII-only font is still usable as a "Latin" font.
fn code_page_bits(cps: &[u32]) -> [u32; 2] {
    let mut out = [0u32; 2];
    let mut set = |bit: u8| out[(bit / 32) as usize] |= 1 << (bit % 32);
    for &(bit, ranges) in CODE_PAGES {
        if !ranges.is_empty() && ranges.iter().all(|&(lo, hi)| covers(cps, lo, hi)) {
            set(bit);
        }
    }
    if covers(cps, 0x30, 0x39) && covers(cps, 0x41, 0x5A) && covers(cps, 0x61, 0x7A) {
        set(0);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// GSUB
// ---------------------------------------------------------------------------------------------

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn off16(x: usize, what: &str) -> Result<u16> {
    u16::try_from(x).map_err(|_| build_err(format!("GSUB {what} exceeds 64 KiB offset range")))
}

fn coverage_table(glyphs: &[u16]) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + glyphs.len() * 2);
    put16(&mut v, 1);
    put16(&mut v, glyphs.len() as u16);
    for g in glyphs {
        put16(&mut v, *g);
    }
    v
}

/// Lookup type 4 (ligature) subtable. `sets` maps first glyph -> `[(remaining components, ligature)]`.
fn ligature_subtable(sets: &BTreeMap<u16, Vec<(Vec<u16>, u16)>>) -> Result<Vec<u8>> {
    let firsts: Vec<u16> = sets.keys().copied().collect();
    let header = 6 + 2 * sets.len();
    let cov = coverage_table(&firsts);
    let mut set_blobs: Vec<Vec<u8>> = Vec::new();
    for ligs in sets.values() {
        let mut blob = Vec::new();
        put16(&mut blob, ligs.len() as u16);
        let table_start = 2 + 2 * ligs.len();
        let mut bodies: Vec<u8> = Vec::new();
        for (rest, lig) in ligs {
            put16(&mut blob, off16(table_start + bodies.len(), "ligature set")?);
            put16(&mut bodies, *lig);
            put16(&mut bodies, (rest.len() + 1) as u16);
            for c in rest {
                put16(&mut bodies, *c);
            }
        }
        blob.extend(bodies);
        set_blobs.push(blob);
    }
    let mut out = Vec::new();
    put16(&mut out, 1);
    put16(&mut out, off16(header, "ligature coverage")?);
    put16(&mut out, sets.len() as u16);
    let mut pos = header + cov.len();
    for b in &set_blobs {
        put16(&mut out, off16(pos, "ligature set")?);
        pos += b.len();
    }
    out.extend(cov);
    for b in set_blobs {
        out.extend(b);
    }
    Ok(out)
}

/// Lookup type 1 (single substitution, format 2) subtable.
fn single_subtable(pairs: &BTreeMap<u16, u16>) -> Vec<u8> {
    let keys: Vec<u16> = pairs.keys().copied().collect();
    let mut out = Vec::new();
    put16(&mut out, 2);
    put16(&mut out, (6 + 2 * pairs.len()) as u16);
    put16(&mut out, pairs.len() as u16);
    for v in pairs.values() {
        put16(&mut out, *v);
    }
    out.extend(coverage_table(&keys));
    out
}

/// Lookup type 3 (alternate substitution) subtable.
fn alternate_subtable(sets: &BTreeMap<u16, Vec<u16>>) -> Result<Vec<u8>> {
    let keys: Vec<u16> = sets.keys().copied().collect();
    let header = 6 + 2 * sets.len();
    let cov = coverage_table(&keys);
    let mut out = Vec::new();
    put16(&mut out, 1);
    put16(&mut out, off16(header, "alternate coverage")?);
    put16(&mut out, sets.len() as u16);
    let mut pos = header + cov.len();
    for alts in sets.values() {
        put16(&mut out, off16(pos, "alternate set")?);
        pos += 2 + 2 * alts.len();
    }
    out.extend(cov);
    for alts in sets.values() {
        put16(&mut out, alts.len() as u16);
        for a in alts {
            put16(&mut out, *a);
        }
    }
    Ok(out)
}

fn valid_feature_tag(tag: &str) -> Option<[u8; 4]> {
    let b = tag.as_bytes();
    if b.len() == 4 && b.iter().all(|c| (0x20..=0x7E).contains(c)) { Some([b[0], b[1], b[2], b[3]]) } else { None }
}

/// `GSUB` bytes plus the longest ligature (for `OS/2.usMaxContext`), or `None` if the font has
/// neither ligatures nor alternates.
fn build_gsub(font: &Font) -> Result<Option<(Vec<u8>, u16)>> {
    let cmap: BTreeMap<char, u16> = {
        let mut m = BTreeMap::new();
        for (c, g) in font.cmap() {
            m.entry(c).or_insert(g);
        }
        m
    };

    // (feature tag, lookup type, subtable)
    let mut lookups: Vec<([u8; 4], u16, Vec<u8>)> = Vec::new();
    let mut max_context = 1u16;

    // liga
    let mut sets: BTreeMap<u16, Vec<(Vec<u16>, u16)>> = BTreeMap::new();
    for (gid, g) in font.glyphs.iter().enumerate() {
        let Some(comps) = &g.ligature else { continue };
        if comps.len() < 2 {
            continue;
        }
        let ids: Option<Vec<u16>> = comps.iter().map(|c| cmap.get(c).copied()).collect();
        let Some(ids) = ids else { continue };
        let entry = sets.entry(ids[0]).or_default();
        let rest = ids[1..].to_vec();
        if entry.iter().all(|(r, _)| *r != rest) {
            max_context = max_context.max(ids.len().min(u16::MAX as usize) as u16);
            entry.push((rest, gid as u16));
        }
    }
    for ligs in sets.values_mut() {
        // Longest first so `ffi` wins over `ff`; ties are ordered by glyph ids for determinism.
        ligs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    }
    if !sets.is_empty() {
        lookups.push((*b"liga", 4, ligature_subtable(&sets)?));
    }

    // alternates: feature tag -> base glyph -> alternates (glyph order)
    let mut alts: BTreeMap<[u8; 4], BTreeMap<u16, Vec<u16>>> = BTreeMap::new();
    for (gid, g) in font.glyphs.iter().enumerate() {
        let (Some(tag), Some(base)) = (&g.feature, &g.alternate_of) else { continue };
        let Some(tag) = valid_feature_tag(tag) else { continue };
        if &tag == b"liga" && !sets.is_empty() {
            continue;
        }
        let Some((base_gid, _)) = font.glyph_by_name(base) else { continue };
        let list = alts.entry(tag).or_default().entry(base_gid).or_default();
        if !list.contains(&(gid as u16)) {
            list.push(gid as u16);
        }
    }
    for (tag, by_base) in &alts {
        if by_base.values().all(|v| v.len() == 1) {
            let pairs: BTreeMap<u16, u16> = by_base.iter().map(|(k, v)| (*k, v[0])).collect();
            lookups.push((*tag, 1, single_subtable(&pairs)));
        } else {
            lookups.push((*tag, 3, alternate_subtable(by_base)?));
        }
    }
    if lookups.is_empty() {
        return Ok(None);
    }
    // Features sorted by tag (spec requirement); lookup index == position in `lookups`.
    lookups.sort_by_key(|(tag, ..)| *tag);

    // ---- Feature list
    let n = lookups.len();
    let mut feature_list = Vec::new();
    put16(&mut feature_list, n as u16);
    let mut feature_bodies = Vec::new();
    for (i, (tag, ..)) in lookups.iter().enumerate() {
        feature_list.extend_from_slice(tag);
        put16(&mut feature_list, off16(2 + 6 * n + feature_bodies.len(), "feature list")?);
        put16(&mut feature_bodies, 0); // featureParams
        put16(&mut feature_bodies, 1);
        put16(&mut feature_bodies, i as u16);
    }
    feature_list.extend(feature_bodies);

    // ---- Script list: DFLT and latn share the same feature set.
    let lang_sys = {
        let mut v = Vec::new();
        put16(&mut v, 0); // lookupOrderOffset
        put16(&mut v, 0xFFFF); // requiredFeatureIndex
        put16(&mut v, n as u16);
        for i in 0..n {
            put16(&mut v, i as u16);
        }
        v
    };
    let script_table = {
        let mut v = Vec::new();
        put16(&mut v, 4); // defaultLangSys
        put16(&mut v, 0); // langSysCount
        v.extend(&lang_sys);
        v
    };
    let mut script_list = Vec::new();
    put16(&mut script_list, 2);
    script_list.extend_from_slice(b"DFLT");
    put16(&mut script_list, 14);
    script_list.extend_from_slice(b"latn");
    put16(&mut script_list, off16(14 + script_table.len(), "script list")?);
    script_list.extend(&script_table);
    script_list.extend(&script_table);

    // ---- Lookup list
    let mut lookup_list = Vec::new();
    put16(&mut lookup_list, n as u16);
    let mut bodies = Vec::new();
    for (_, kind, sub) in &lookups {
        put16(&mut lookup_list, off16(2 + 2 * n + bodies.len(), "lookup list")?);
        put16(&mut bodies, *kind);
        put16(&mut bodies, 0); // lookupFlag
        put16(&mut bodies, 1); // subTableCount
        put16(&mut bodies, 8); // subtable offset
        bodies.extend(sub);
    }
    lookup_list.extend(bodies);

    let mut gsub = Vec::new();
    put16(&mut gsub, 1);
    put16(&mut gsub, 0);
    let script_off = 10usize;
    let feature_off = script_off + script_list.len();
    let lookup_off = feature_off + feature_list.len();
    put16(&mut gsub, script_off as u16);
    put16(&mut gsub, off16(feature_off, "script list")?);
    put16(&mut gsub, off16(lookup_off, "feature list")?);
    gsub.extend(script_list);
    gsub.extend(feature_list);
    gsub.extend(lookup_list);
    Ok(Some((gsub, max_context)))
}

// ---------------------------------------------------------------------------------------------
// common_tables
// ---------------------------------------------------------------------------------------------

/// Build `head hhea hmtx cmap name OS/2 post` (+ `GSUB` when the font has ligature or alternate
/// glyphs, `GPOS` when it has kerning pairs, and legacy `kern` for TrueType) from the original outlines.
///
/// Excludes `maxp`, `glyf`, `loca`, `gasp`, `prep` and `CFF `. Tables are returned sorted by tag.
/// Ligature glyphs whose component characters are not mapped are skipped. Errors on an empty
/// glyph list, `unitsPerEm` outside 16..=16384, > 65535 glyphs, or coordinates beyond 16 bits.
pub fn common_tables(font: &Font, flavor: Flavor) -> Result<Vec<Table>> {
    let bounds = outline_bounds(font)?;
    common_tables_with_bounds(font, flavor, &bounds)
}

/// Like [`common_tables`] but with caller-supplied per-glyph bounds (index = glyph id).
///
/// The TrueType writer passes the control-box bounds of the quadratic outlines it wrote so that
/// `hmtx` left side bearings equal `glyf.xMin` and `head`/`OS/2`/`hhea` extents always enclose
/// the real glyph data.
pub fn common_tables_with_bounds(font: &Font, flavor: Flavor, bounds: &[Option<GlyphBounds>]) -> Result<Vec<Table>> {
    common_tables_extra(font, flavor, bounds, &Extras::default())
}

/// `(ascent, descent)` extents over the default master and every other master of a multi-weight
/// font (cubic control boxes, so never below what a writer emits): the one value all `OS/2`
/// `usWinAscent` / `usWinDescent` of the family must share, so the line box does not jump when the
/// weight changes. `None` for a static font.
pub fn family_win_extent(font: &Font) -> Option<(i32, i32)> {
    let var = font.variation.as_ref()?;
    let (mut asc, mut desc) = (0f64, 0f64);
    let mut scan = |path: &kurbo::BezPath| {
        for el in path.elements() {
            let pts: &[kurbo::Point] = match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => std::slice::from_ref(p),
                kurbo::PathEl::QuadTo(a, b) => &[*a, *b],
                kurbo::PathEl::CurveTo(a, b, c) => &[*a, *b, *c],
                kurbo::PathEl::ClosePath => &[],
            };
            for p in pts {
                asc = asc.max(p.y);
                desc = desc.max(-p.y);
            }
        }
    };
    for g in &font.glyphs {
        scan(&g.outline);
    }
    for m in &var.masters {
        for g in &m.glyphs {
            scan(&g.outline);
        }
    }
    Some((asc.ceil() as i32, desc.ceil() as i32))
}

/// What the variable-font builder adds to the shared tables.
#[derive(Default)]
pub(crate) struct Extras {
    /// A finished (variable) `GPOS` that replaces the font's static kerning; no legacy `kern`.
    pub gpos: Option<Vec<u8>>,
    /// Additional `name` records (IDs 256 and up) for axes and instances.
    pub names: Vec<(u16, String)>,
    /// `(ascent, descent)` extents over every master, widening `OS/2.usWinAscent/Descent` so heavier
    /// weights do not clip on Windows.
    pub win_extent: Option<(i32, i32)>,
    /// The style name of the font (the variable font's default instance), instead of the one
    /// derived from `names.subfamily` / `style.weight`.
    pub style: Option<String>,
}

pub(crate) fn common_tables_extra(
    font: &Font,
    flavor: Flavor,
    bounds: &[Option<GlyphBounds>],
    extras: &Extras,
) -> Result<Vec<Table>> {
    let m = &font.metrics;
    if font.glyphs.is_empty() {
        return Err(build_err("font has no glyphs"));
    }
    if font.glyphs.len() > u16::MAX as usize {
        return Err(build_err(format!("font has {} glyphs; the limit is 65535", font.glyphs.len())));
    }
    if bounds.len() != font.glyphs.len() {
        return Err(build_err("glyph bounds do not match the glyph list"));
    }
    if !(16..=16384).contains(&m.units_per_em) {
        return Err(build_err(format!("unitsPerEm {} is outside 16..=16384", m.units_per_em)));
    }
    let upem = m.units_per_em as i32;
    let rn = resolve_names_as(font, extras.style.as_deref());

    // --- aggregate statistics -------------------------------------------------------------
    let advances: Vec<u16> = font.glyphs.iter().map(|g| g.advance).collect();
    let extent = bounds.iter().flatten().copied().reduce(GlyphBounds::union);
    let (x_min, y_min, x_max, y_max) = extent.map_or((0, 0, 0, 0), |b| (b.x_min, b.y_min, b.x_max, b.y_max));

    let ascent = m.ascent.unsigned_abs() as i32;
    let descent = m.descent.unsigned_abs() as i32;
    let ascent16 = ascent.min(i16::MAX as i32) as i16;
    let descent16 = descent.min(i16::MAX as i32) as i16;

    // --- head -----------------------------------------------------------------------------
    // Baseline at y = 0 and, because every hmtx lsb is the glyph's xMin, lsb point at x = 0.
    let flags = HeadFlags::BASELINE_AT_Y_0 | HeadFlags::LSB_AT_X_0;
    let mut mac_style = MacStyle::empty();
    if rn.bold {
        mac_style |= MacStyle::BOLD;
    }
    if rn.italic {
        mac_style |= MacStyle::ITALIC;
    }
    let ts = LongDateTime::new((font.timestamp.saturating_add(MAC_EPOCH_OFFSET)).max(0));
    let head = Head {
        font_revision: Fixed::from_f64(rn.revision),
        flags,
        units_per_em: m.units_per_em,
        created: ts,
        modified: ts,
        x_min,
        y_min,
        x_max,
        y_max,
        mac_style,
        lowest_rec_ppem: 6,
        font_direction_hint: 2,
        index_to_loc_format: 0,
        ..Head::default()
    };
    let head = dump_table(&head).map_err(|e| build_err(format!("head: {e}")))?;

    // --- hmtx / hhea ----------------------------------------------------------------------
    let lsb = |i: usize| bounds[i].map_or(0, |b| b.x_min);
    let mut n_metrics = advances.len();
    while n_metrics > 1 && advances[n_metrics - 1] == advances[n_metrics - 2] {
        n_metrics -= 1;
    }
    let h_metrics: Vec<LongMetric> = (0..n_metrics).map(|i| LongMetric::new(advances[i], lsb(i))).collect();
    let tail_lsb: Vec<i16> = (n_metrics..advances.len()).map(lsb).collect();
    let hmtx = dump_table(&Hmtx::new(h_metrics, tail_lsb)).map_err(|e| build_err(format!("hmtx: {e}")))?;

    let advance_max = advances.iter().copied().max().unwrap_or(0);
    let min_lsb = bounds.iter().flatten().map(|b| b.x_min).min().unwrap_or(0);
    let min_rsb = bounds
        .iter()
        .zip(&advances)
        .filter_map(|(b, a)| b.map(|b| (*a as i32 - b.x_max as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16))
        .min()
        .unwrap_or(0);
    let angle = if font.style.italic_angle.is_finite() { font.style.italic_angle as f64 } else { 0.0 };
    let angle = angle.clamp(-89.0, 89.0);
    let (caret_rise, caret_run) = if angle == 0.0 {
        (1i16, 0i16)
    } else {
        (1000, (1000.0 * (-angle.to_radians()).tan()).round().clamp(-32768.0, 32767.0) as i16)
    };
    let hhea = Hhea {
        ascender: FWord::new(ascent16),
        descender: FWord::new(-descent16),
        line_gap: FWord::new(m.line_gap),
        advance_width_max: UfWord::new(advance_max),
        min_left_side_bearing: FWord::new(min_lsb),
        min_right_side_bearing: FWord::new(min_rsb),
        x_max_extent: FWord::new(x_max),
        caret_slope_rise: caret_rise,
        caret_slope_run: caret_run,
        caret_offset: 0,
        number_of_h_metrics: n_metrics as u16,
    };
    let hhea = dump_table(&hhea).map_err(|e| build_err(format!("hhea: {e}")))?;

    // --- cmap -----------------------------------------------------------------------------
    let mappings = font.cmap();
    let cmap = Cmap::from_mappings(mappings.iter().map(|(c, g)| (*c, GlyphId::new(*g as u32))))
        .map_err(|e| build_err(format!("cmap: {e}")))?;
    let cmap = dump_table(&cmap).map_err(|e| build_err(format!("cmap: {e}")))?;
    let cps: Vec<u32> = mappings.iter().map(|(c, _)| *c as u32).collect();

    // --- GSUB -----------------------------------------------------------------------------
    let gsub = build_gsub(font)?;
    let mut max_context = gsub.as_ref().map_or(1, |(_, c)| *c);

    // --- GPOS kern (+ legacy kern for TrueType) ---------------------------------------------
    // A pair adjustment looks at two glyphs, so it raises usMaxContext to at least 2.
    let kerning = if extras.gpos.is_some() { None } else { build_kerning(font, flavor)? };
    if kerning.is_some() || extras.gpos.is_some() {
        max_context = max_context.max(2);
    }

    // --- OS/2 -----------------------------------------------------------------------------
    let nonzero: Vec<u32> = advances.iter().filter(|a| **a > 0).map(|a| *a as u32).collect();
    let avg_width =
        if nonzero.is_empty() { 0 } else { (nonzero.iter().sum::<u32>() as f64 / nonzero.len() as f64).round() as i16 };
    let ur = unicode_range_bits(&cps);
    let cp = code_page_bits(&cps);
    let first_char = cps.iter().find(|c| **c <= 0xFFFF).copied().unwrap_or(0).min(0xFFFF) as u16;
    let last_char = cps.last().copied().map_or(0, |c| c.min(0xFFFF)) as u16;
    let (mut win_ascent, mut win_descent) = match extent {
        Some(b) => ((b.y_max.max(0) as i32).max(ascent), (-(b.y_min.min(0) as i32)).max(descent)),
        None => (ascent, descent),
    };
    if let Some((a, d)) = extras.win_extent {
        // The family extent is exact, not a floor: every weight and the variable font must carry the
        // same usWin values, so the line box never depends on one instance's own quadratic points.
        win_ascent = a.max(ascent);
        win_descent = d.max(descent);
    }
    let mut sel = SelectionFlags::USE_TYPO_METRICS;
    if rn.italic {
        sel |= SelectionFlags::ITALIC;
    }
    if rn.oblique {
        sel |= SelectionFlags::OBLIQUE;
    }
    if rn.bold {
        sel |= SelectionFlags::BOLD;
    }
    if !rn.bold && !rn.italic {
        sel |= SelectionFlags::REGULAR;
    }
    let scale = |f: f64| (upem as f64 * f).round() as i16;
    let underline_thickness = if m.underline_thickness > 0 { m.underline_thickness } else { scale(0.05) };
    let strike_pos = if m.x_height > 0 { m.x_height / 2 } else { scale(0.25) };
    let os2 = Os2 {
        x_avg_char_width: avg_width,
        us_weight_class: font.style.weight.clamp(1, 1000),
        us_width_class: font.style.width.clamp(1, 9),
        fs_type: 0,
        y_subscript_x_size: scale(0.65),
        y_subscript_y_size: scale(0.6),
        y_subscript_x_offset: 0,
        y_subscript_y_offset: scale(0.075),
        y_superscript_x_size: scale(0.65),
        y_superscript_y_size: scale(0.6),
        y_superscript_x_offset: 0,
        y_superscript_y_offset: scale(0.35),
        y_strikeout_size: underline_thickness,
        y_strikeout_position: strike_pos,
        s_family_class: 0,
        panose_10: [0; 10],
        ul_unicode_range_1: ur[0],
        ul_unicode_range_2: ur[1],
        ul_unicode_range_3: ur[2],
        ul_unicode_range_4: ur[3],
        ach_vend_id: Tag::new(&rn.vendor_id),
        fs_selection: sel,
        us_first_char_index: first_char,
        us_last_char_index: last_char,
        s_typo_ascender: ascent16,
        s_typo_descender: -descent16,
        s_typo_line_gap: m.line_gap,
        us_win_ascent: win_ascent.clamp(0, u16::MAX as i32) as u16,
        us_win_descent: win_descent.clamp(0, u16::MAX as i32) as u16,
        ul_code_page_range_1: Some(cp[0]),
        ul_code_page_range_2: Some(cp[1]),
        sx_height: Some(m.x_height),
        s_cap_height: Some(m.cap_height),
        us_default_char: Some(0),
        us_break_char: Some(0x20),
        us_max_context: Some(max_context),
        us_lower_optical_point_size: None,
        us_upper_optical_point_size: None,
    };
    let os2 = dump_table(&os2).map_err(|e| build_err(format!("OS/2: {e}")))?;

    // --- name -----------------------------------------------------------------------------
    let name = build_name(font, &rn, &extras.names)?;

    // --- post -----------------------------------------------------------------------------
    let mut post = match flavor {
        Flavor::TrueType => {
            let names = post_glyph_names(font);
            Post::new_v2(names.iter().map(String::as_str))
        }
        Flavor::Cff => Post { version: write_fonts::types::Version16Dot16::VERSION_3_0, ..Post::default() },
    };
    post.italic_angle = Fixed::from_f64(angle);
    post.underline_position = FWord::new(if m.underline_position != 0 { m.underline_position } else { scale(-0.1) });
    post.underline_thickness = FWord::new(underline_thickness);
    post.is_fixed_pitch = is_fixed_pitch(&advances) as u32;
    let post = dump_table(&post).map_err(|e| build_err(format!("post: {e}")))?;

    let mut tables: Vec<Table> = vec![
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"cmap", cmap),
        (*b"name", name),
        (*b"OS/2", os2),
        (*b"post", post),
    ];
    if let Some((g, _)) = gsub {
        tables.push((*b"GSUB", g));
    }
    if let Some(g) = &extras.gpos {
        tables.push((*b"GPOS", g.clone()));
    }
    if let Some(k) = kerning {
        tables.push((*b"GPOS", k.gpos));
        if let Some(kern) = k.kern {
            tables.push((*b"kern", kern));
        }
    }
    tables.sort_by_key(|(t, _)| *t);
    Ok(tables)
}

/// A font is fixed pitch when every glyph with an advance has the same one.
fn is_fixed_pitch(advances: &[u16]) -> bool {
    let set: BTreeSet<u16> = advances.iter().copied().filter(|a| *a > 0).collect();
    set.len() == 1 && advances.iter().filter(|a| **a > 0).count() >= 2
}

/// Valid, unique glyph names for `post` format 2 (invalid ones become `glyph<gid>`).
pub fn post_glyph_names(font: &Font) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    font.glyphs
        .iter()
        .enumerate()
        .map(|(gid, g)| {
            let valid = !g.name.is_empty()
                && g.name.len() <= 63
                && g.name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
                && !g.name.as_bytes()[0].is_ascii_digit();
            let name = if gid == 0 {
                ".notdef".to_string()
            } else if valid && !seen.contains(&g.name) {
                g.name.clone()
            } else {
                format!("glyph{gid}")
            };
            seen.insert(name.clone());
            name
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// maxp (CFF), head patching, assembly
// ---------------------------------------------------------------------------------------------

/// `maxp` version 0.5 (CFF flavour): 6 bytes.
pub fn maxp_cff(num_glyphs: u16) -> Table {
    let mut v = Vec::with_capacity(6);
    v.extend_from_slice(&0x0000_5000u32.to_be_bytes());
    v.extend_from_slice(&num_glyphs.to_be_bytes());
    (*b"maxp", v)
}

/// Set `head.indexToLocFormat` (0 = short, 1 = long) in an already serialised `head` table.
/// Must be called before [`assemble`]. Ignores a `head` shorter than 54 bytes.
pub fn set_loca_format(head: &mut [u8], long: bool) {
    if let Some(b) = head.get_mut(HEAD_LOCA_FORMAT_OFFSET..HEAD_LOCA_FORMAT_OFFSET + 2) {
        b.copy_from_slice(&(long as i16).to_be_bytes());
    }
}

/// sfnt table checksum: wrapping sum of big-endian `u32` words, zero padded.
pub fn table_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in data.chunks(4) {
        let mut w = [0u8; 4];
        w[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(w));
    }
    sum
}

/// Serialise tables into an sfnt: header, tag-sorted directory, checksums, 4-byte padding and
/// `head.checkSumAdjustment`. A duplicated tag keeps its first occurrence.
pub fn assemble(mut tables: Vec<Table>, flavor: Flavor) -> Vec<u8> {
    tables.sort_by_key(|(tag, _)| *tag); // stable: first duplicate stays first
    tables.dedup_by_key(|(tag, _)| *tag);
    let n = tables.len();
    let entry_selector = if n == 0 { 0 } else { n.ilog2() as u16 };
    let search_range = if n == 0 { 0 } else { (1u16 << entry_selector) * 16 };
    let range_shift = (n as u16) * 16 - search_range;

    let mut out = Vec::new();
    let version: u32 = match flavor {
        Flavor::TrueType => 0x0001_0000,
        Flavor::Cff => u32::from_be_bytes(*b"OTTO"),
    };
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut offset = 12 + 16 * n;
    let mut head_offset = None;
    let mut body: Vec<u8> = Vec::new();
    for (tag, data) in &mut tables {
        if tag == b"head" && data.len() >= HEAD_ADJUSTMENT_OFFSET + 4 {
            data[HEAD_ADJUSTMENT_OFFSET..HEAD_ADJUSTMENT_OFFSET + 4].fill(0);
            head_offset = Some(body.len());
        }
        out.extend_from_slice(tag);
        out.extend_from_slice(&table_checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        let pad = (4 - data.len() % 4) % 4;
        body.extend(std::iter::repeat_n(0u8, pad));
        offset += data.len() + pad;
    }
    out.extend(body);

    if let Some(h) = head_offset {
        let adj = CHECKSUM_MAGIC.wrapping_sub(table_checksum(&out));
        let at = 12 + 16 * n + h + HEAD_ADJUSTMENT_OFFSET;
        out[at..at + 4].copy_from_slice(&adj.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::{FontMetrics, FontNames, Glyph, GlyphKind, StyleConfig};

    fn font_with(names: FontNames, style: StyleConfig) -> Font {
        Font {
            kerning: Vec::new(),
            variation: None,
            names,
            style,
            metrics: FontMetrics {
                units_per_em: 1000,
                ascent: 800,
                descent: 200,
                line_gap: 0,
                cap_height: 700,
                x_height: 500,
                underline_position: -100,
                underline_thickness: 50,
            },
            glyphs: vec![Glyph {
                name: ".notdef".into(),
                codepoints: vec![],
                ligature: None,
                feature: None,
                alternate_of: None,
                outline: kurbo::BezPath::new(),
                advance: 500,
                kind: GlyphKind::Generated,
                source: None,
            }],
            timestamp: 0,
        }
    }

    fn names(family: &str, sub: &str) -> FontNames {
        FontNames { family: family.into(), subfamily: sub.into(), ..FontNames::default() }
    }

    #[test]
    fn ribbi_and_typographic_names() {
        let r = resolve_names(&font_with(names("My Font", "Bold Italic"), StyleConfig::default()));
        assert_eq!((r.family.as_str(), r.subfamily.as_str()), ("My Font", "Bold Italic"));
        assert!(r.bold && r.italic && r.typographic_family.is_none());
        assert_eq!(r.postscript_name, "MyFont-BoldItalic");
        assert_eq!(r.unique_id, "1.000;NONE;MyFont-BoldItalic");

        let r = resolve_names(&font_with(names("My Font", "Light Oblique"), StyleConfig::default()));
        assert_eq!((r.family.as_str(), r.subfamily.as_str()), ("My Font Light", "Italic"));
        assert_eq!(r.typographic_family.as_deref(), Some("My Font"));
        assert_eq!(r.typographic_subfamily.as_deref(), Some("Light Oblique"));
        assert!(r.oblique && r.italic && !r.bold);

        let r = resolve_names(&font_with(names("F", "Extra Bold"), StyleConfig::default()));
        assert_eq!(r.family, "F Extra Bold");
        assert_eq!(r.subfamily, "Regular");
        assert!(!r.bold);

        // empty family falls back; derived subfamily from flags
        let style = StyleConfig { weight: 700, italic: true, ..StyleConfig::default() };
        let r = resolve_names(&font_with(names("  ", ""), style));
        assert_eq!(r.family, "MyFont");
        assert_eq!(r.subfamily, "Bold Italic");
    }

    #[test]
    fn postscript_name_is_sanitised() {
        let mut n = names("Ünï Fönt [x]", "Regular");
        let r = resolve_names(&font_with(n.clone(), StyleConfig::default()));
        assert!(r.postscript_name.bytes().all(|b| b.is_ascii_graphic()));
        assert!(!r.postscript_name.contains(['[', ']', ' ']));
        n.postscript_name = Some("My Custom/Name".into());
        assert_eq!(resolve_names(&font_with(n.clone(), StyleConfig::default())).postscript_name, "MyCustomName");
        n.postscript_name = Some("x".repeat(100));
        assert_eq!(resolve_names(&font_with(n, StyleConfig::default())).postscript_name.len(), 63);
    }

    #[test]
    fn vendor_and_version_parsing() {
        assert_eq!(vendor_tag("AB"), *b"AB  ");
        assert_eq!(vendor_tag(""), *b"NONE");
        assert_eq!(vendor_tag("   "), *b"NONE");
        assert_eq!(vendor_tag("ÄÖBCDEF"), *b"BCDE");
        assert_eq!(parse_revision("Version 2.5"), 2.5);
        assert_eq!(parse_revision("1.002.3"), 1.002);
        assert_eq!(parse_revision("garbage"), 1.0);
    }

    #[test]
    fn unicode_ranges_and_code_pages() {
        let ascii: Vec<u32> = (0x20..0x7F).collect();
        let r = unicode_range_bits(&ascii);
        assert_eq!(r, [1, 0, 0, 0]);
        assert_eq!(code_page_bits(&ascii)[0] & 1, 1, "ASCII letters/digits => Latin 1 bit");
        let astral = [0x41u32, 0x1F600];
        assert_ne!(unicode_range_bits(&astral)[1] & (1 << 25), 0, "bit 57");
        assert_eq!(code_page_bits(&astral), [0, 0]);
        // full Latin-1 + cp1252 extras covers bit 0 and Latin 2? (no: needs its own repertoire)
        let mut latin1: Vec<u32> = (0x20..0x7F).chain(0xA0..0x100).collect();
        latin1.extend([0x152, 0x153, 0x160, 0x161, 0x178, 0x17D, 0x17E, 0x192, 0x2C6, 0x2DC]);
        latin1.extend(0x2013..=0x203A);
        latin1.extend([0x20AC, 0x2122]);
        latin1.sort();
        latin1.dedup();
        assert_eq!(code_page_bits(&latin1)[0] & 1, 1);
    }

    #[test]
    fn assemble_pads_sorts_and_checksums() {
        let tables = vec![(*b"zzzz", vec![1, 2, 3]), (*b"head", vec![0u8; 54]), (*b"aaaa", vec![9; 4])];
        let out = assemble(tables, Flavor::Cff);
        assert_eq!(&out[..4], b"OTTO");
        assert_eq!(u16::from_be_bytes([out[4], out[5]]), 3);
        assert_eq!(&out[12..16], b"aaaa");
        assert_eq!(out.len() % 4, 0);
        assert_eq!(table_checksum(&out), CHECKSUM_MAGIC);
        // searchRange / entrySelector / rangeShift for 3 tables
        assert_eq!(u16::from_be_bytes([out[6], out[7]]), 32);
        assert_eq!(u16::from_be_bytes([out[8], out[9]]), 1);
        assert_eq!(u16::from_be_bytes([out[10], out[11]]), 16);
        // empty input does not panic
        assert_eq!(assemble(Vec::new(), Flavor::TrueType).len(), 12);
    }

    #[test]
    fn maxp_cff_layout() {
        let (tag, data) = maxp_cff(258);
        assert_eq!(&tag, b"maxp");
        assert_eq!(data, [0, 0, 0x50, 0, 0x01, 0x02]);
    }

    #[test]
    fn loca_format_patch() {
        let mut head = vec![0u8; 54];
        set_loca_format(&mut head, true);
        assert_eq!(&head[50..52], &[0, 1]);
        set_loca_format(&mut head, false);
        assert_eq!(&head[50..52], &[0, 0]);
        let mut short = vec![0u8; 10];
        set_loca_format(&mut short, true); // must not panic
    }
}
