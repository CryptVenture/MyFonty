//! Structural validation of an sfnt (TrueType or CFF flavoured).
//!
//! [`validate`] returns only `Warning`/`Error` findings (empty = clean); [`describe`] returns a
//! one-line `Info` summary. Codes:
//!
//! | code  | meaning |
//! |-------|---------|
//! | MF090 | informational summary ([`describe`]) |
//! | MF091 | the file (or a table) does not parse |
//! | MF092 | a table required for the flavour is missing |
//! | MF093 | table checksum, `head.checkSumAdjustment`, directory order/alignment |
//! | MF094 | `cmap` points at a missing glyph, `.notdef` is not glyph 0 |
//! | MF095 | `hmtx` / `hhea` / `maxp` / `loca` / `glyf` consistency |
//! | MF096 | glyph bounding boxes vs `head`, `hmtx` lsb and OS/2 win metrics |
//! | MF097 | `name` table completeness (IDs 1-6 on Windows and Macintosh) |
//! | MF098 | `head` / `OS/2` sanity (unitsPerEm, magic, weight/width, style bits) |
//! | MF099 | `post` glyph names invalid or duplicated |
//! | MF100 | `GPOS` does not parse, or its script/feature/lookup wiring dangles |
//! | MF101 | a `GPOS` / `kern` glyph id is >= `maxp.numGlyphs` |
//! | MF102 | `GPOS` coverage / class definition / class matrix malformed |
//! | MF103 | legacy `kern` table malformed (length, ordering, search fields) |
//! | MF110 | `fvar` malformed, or variation tables disagree about the axes (see `validate_var`) |
//! | MF111 | `fvar` instance: coordinate outside the axis range, or a missing name ID |
//! | MF112 | `STAT` malformed, or it names an axis / name ID that does not exist |
//! | MF113 | `avar` malformed (segment map count, ordering, fixed points) |
//! | MF114 | `gvar` header: glyph count, axis count, shared tuples, offsets |
//! | MF115 | `gvar` glyph data: tuples do not decode, or point counts differ from `glyf` + 4 phantom points |
//! | MF116 | `HVAR` / `MVAR` malformed, or an index points at a missing delta set |
//! | MF117 | `GDEF` `ItemVariationStore` malformed |
//! | MF118 | a `GPOS` `VariationIndex` device table references a missing delta set / `GDEF` store |
//! | MF119 | variable font consistency (outlines that cannot vary, `OS/2` weight vs `fvar` default) |
//! | MF160 | `MVAR` value tag unknown, repeated or out of binary order |
//! | MF161 | `MVAR` drives a metric (underline, strikeout, heights, ascent) to an impossible value at an axis extreme |
//! | MF162 | the named instance at the default weight disagrees with the font's style name / bold bit |
//! | MF163 | an `fvar` instance has no `STAT` axis value, or `STAT` calls it something else |
//! | MF147 | the italic bit of `OS/2.fsSelection` and `head.macStyle` disagree |
//! | MF148 | the style name (IDs 2 / 17) disagrees with the italic bit, or `REGULAR` is set together with `ITALIC` |
//! | MF149 | `hhea` caret slope does not match `post.italicAngle` |

use kurbo::{BezPath, Shape};
use myfonty_model::Diagnostic;
use read_fonts::{
    FontRef, TableProvider,
    tables::{glyf::Glyph as GlyfGlyph, os2::SelectionFlags},
    types::{GlyphId, Tag},
};
use skrifa::{
    MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};

use crate::common::{GlyphBounds, table_checksum};

const CHECKSUM_MAGIC: u32 = 0xB1B0_AFBA;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    TrueType,
    Cff,
}

pub(crate) struct Report(pub(crate) Vec<Diagnostic>);

impl Report {
    pub(crate) fn err(&mut self, code: &str, msg: impl Into<String>) {
        self.0.push(Diagnostic::error(code, msg));
    }
    pub(crate) fn warn(&mut self, code: &str, msg: impl Into<String>) {
        self.0.push(Diagnostic::warning(code, msg));
    }
}

fn kind_of(sfnt: &[u8]) -> Option<Kind> {
    match sfnt.get(..4)? {
        [0, 1, 0, 0] | b"true" => Some(Kind::TrueType),
        b"OTTO" => Some(Kind::Cff),
        _ => None,
    }
}

fn tag_str(t: &[u8]) -> String {
    String::from_utf8_lossy(t).into_owned()
}

/// Validate an sfnt. Returns `Warning` and `Error` findings; an empty list means clean.
pub fn validate(sfnt: &[u8]) -> Vec<Diagnostic> {
    let mut r = Report(Vec::new());
    let Some(kind) = kind_of(sfnt) else {
        r.err("MF091", "not a TrueType/OpenType font (unknown sfnt version or file too short)");
        return r.0;
    };
    let font = match FontRef::new(sfnt) {
        Ok(f) => f,
        Err(e) => {
            r.err("MF091", format!("font does not parse: {e}"));
            return r.0;
        }
    };

    check_directory(&font, sfnt, &mut r);
    check_required(&font, kind, &mut r);

    let n_glyphs = match font.maxp() {
        Ok(m) => Some(m.num_glyphs()),
        Err(e) => {
            r.err("MF091", format!("maxp does not parse: {e}"));
            None
        }
    };
    let head = match font.head() {
        Ok(h) => Some(h),
        Err(e) => {
            r.err("MF091", format!("head does not parse: {e}"));
            None
        }
    };
    if let Some(h) = &head {
        check_head(h, &font, &mut r);
    }
    if let Some(n) = n_glyphs {
        check_metrics_tables(&font, n, &mut r);
        check_cmap(&font, n, &mut r);
        check_post(&font, n, &mut r);
        check_kerning(&font, n, &mut r);
        crate::validate_var::check_variable(&font, kind == Kind::TrueType, n, &mut r);
        if let Some(h) = &head {
            check_glyphs(&font, kind, n, h, &mut r);
        }
    }
    check_name(&font, &mut r);
    check_os2(&font, &mut r);
    check_italic(&font, &mut r);
    r.0
}

/// One-line `Info` (MF090) summary, or `None` if the font cannot be parsed.
pub fn describe(sfnt: &[u8]) -> Option<Diagnostic> {
    let kind = kind_of(sfnt)?;
    let font = FontRef::new(sfnt).ok()?;
    let n = font.maxp().ok()?.num_glyphs();
    let upem = font.head().ok()?.units_per_em();
    let tables = font.table_directory().table_records().len();
    let flavour = if kind == Kind::Cff { "OpenType/CFF" } else { "TrueType" };
    Some(Diagnostic::info(
        "MF090",
        format!("{flavour}: {n} glyphs, unitsPerEm {upem}, {tables} tables, {} bytes", sfnt.len()),
    ))
}

// ---------------------------------------------------------------------------------------------

fn check_directory(font: &FontRef, sfnt: &[u8], r: &mut Report) {
    let recs = font.table_directory().table_records();
    let mut prev: Option<[u8; 4]> = None;
    let mut ranges: Vec<(u32, u32, String)> = Vec::new();
    let mut head_adjustment_ok = true;
    for rec in recs.iter() {
        let tag = rec.tag().to_be_bytes();
        let name = tag_str(&tag);
        if let Some(p) = prev
            && p >= tag
        {
            r.err("MF093", format!("table directory is not sorted by tag ({} before {name})", tag_str(&p)));
        }
        prev = Some(tag);
        let (off, len) = (rec.offset(), rec.length());
        let end = off as u64 + len as u64;
        if end > sfnt.len() as u64 {
            r.err("MF091", format!("table `{name}` extends past the end of the file"));
            continue;
        }
        if off % 4 != 0 {
            r.err("MF093", format!("table `{name}` is not 4-byte aligned"));
        }
        ranges.push((off, off + len, name.clone()));
        let mut data = sfnt[off as usize..end as usize].to_vec();
        if &tag == b"head" {
            if data.len() >= 12 {
                data[8..12].fill(0);
            } else {
                head_adjustment_ok = false;
            }
        }
        let sum = table_checksum(&data);
        if sum != rec.checksum() {
            r.err(
                "MF093",
                format!("table `{name}` checksum is {:#010x}, directory says {:#010x}", sum, rec.checksum()),
            );
        }
    }
    ranges.sort();
    for w in ranges.windows(2) {
        if w[0].1 > w[1].0 {
            r.err("MF093", format!("tables `{}` and `{}` overlap", w[0].2, w[1].2));
        }
    }
    if head_adjustment_ok && font.table_data(Tag::new(b"head")).is_some() && table_checksum(sfnt) != CHECKSUM_MAGIC {
        r.err("MF093", "whole-file checksum does not match head.checkSumAdjustment (expected sum 0xB1B0AFBA)");
    }
}

fn check_required(font: &FontRef, kind: Kind, r: &mut Report) {
    let mut required: Vec<&[u8; 4]> = vec![b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"name", b"OS/2", b"post"];
    match kind {
        Kind::TrueType => required.extend([b"glyf", b"loca"]),
        Kind::Cff => required.push(b"CFF "),
    }
    for t in required {
        if font.table_data(Tag::new(t)).is_none() {
            r.err("MF092", format!("required table `{}` is missing", tag_str(t)));
        }
    }
}

fn check_head(h: &read_fonts::tables::head::Head, font: &FontRef, r: &mut Report) {
    if h.magic_number() != 0x5F0F_3CF5 {
        r.err("MF098", format!("head.magicNumber is {:#010x}", h.magic_number()));
    }
    let upem = h.units_per_em();
    if !(16..=16384).contains(&upem) {
        r.err("MF098", format!("head.unitsPerEm {upem} is outside 16..=16384"));
    }
    if !matches!(h.index_to_loc_format(), 0 | 1) {
        r.err("MF098", format!("head.indexToLocFormat {} is not 0 or 1", h.index_to_loc_format()));
    }
    if h.x_min() > h.x_max() || h.y_min() > h.y_max() {
        r.err("MF098", "head bounding box is inverted");
    }
    if let Ok(os2) = font.os2() {
        let mac_bold = h.mac_style().contains(read_fonts::tables::head::MacStyle::BOLD);
        let mac_italic = h.mac_style().contains(read_fonts::tables::head::MacStyle::ITALIC);
        let sel = os2.fs_selection();
        if mac_bold != sel.contains(SelectionFlags::BOLD) {
            r.warn("MF098", "head.macStyle bold bit disagrees with OS/2.fsSelection");
        }
        if mac_italic != sel.contains(SelectionFlags::ITALIC) {
            r.warn("MF098", "head.macStyle italic bit disagrees with OS/2.fsSelection");
        }
    }
}

fn check_metrics_tables(font: &FontRef, n: u16, r: &mut Report) {
    if let Ok(hhea) = font.hhea() {
        let nm = hhea.number_of_h_metrics();
        if nm == 0 || nm > n {
            r.err("MF095", format!("hhea.numberOfHMetrics {nm} is invalid for {n} glyphs"));
        } else if let Some(data) = font.table_data(Tag::new(b"hmtx")) {
            let need = nm as usize * 4 + (n - nm) as usize * 2;
            if data.len() < need {
                r.err("MF095", format!("hmtx is {} bytes, {need} required for {n} glyphs", data.len()));
            }
        }
    }
}

fn check_cmap(font: &FontRef, n: u16, r: &mut Report) {
    let cmap = match font.cmap() {
        Ok(c) => c,
        Err(e) => {
            r.err("MF091", format!("cmap does not parse: {e}"));
            return;
        }
    };
    let mut has_unicode = false;
    for rec in cmap.encoding_records() {
        let (p, e) = (rec.platform_id() as u16, rec.encoding_id());
        let sub = match rec.subtable(cmap.offset_data()) {
            Ok(s) => s,
            Err(err) => {
                r.err("MF091", format!("cmap subtable ({p},{e}) does not parse: {err}"));
                continue;
            }
        };
        if matches!((p, e), (0, _) | (3, 1) | (3, 10)) {
            has_unicode = true;
        }
        let mut bad = 0usize;
        let mut first_bad = None;
        let mut mapped_to_notdef = 0usize;
        for (cp, gid) in sub.iter() {
            if gid.to_u32() >= n as u32 {
                bad += 1;
                first_bad.get_or_insert((cp, gid.to_u32()));
            } else if gid.to_u32() == 0 && cp != 0xFFFF {
                // (U+FFFF -> 0 is the format 4 terminator segment, not a real mapping)
                mapped_to_notdef += 1;
            }
        }
        if let Some((cp, gid)) = first_bad {
            r.err(
                "MF094",
                format!("cmap ({p},{e}): {bad} code point(s) map past the last glyph (e.g. U+{cp:04X} -> gid {gid}, font has {n} glyphs)"),
            );
        }
        if mapped_to_notdef > 0 {
            r.warn("MF094", format!("cmap ({p},{e}): {mapped_to_notdef} code point(s) map to .notdef"));
        }
    }
    if !has_unicode {
        r.err("MF094", "cmap has no Unicode subtable (platform 0, or Windows (3,1)/(3,10))");
    }
}

fn valid_glyph_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 63
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        && !n.as_bytes()[0].is_ascii_digit()
}

fn check_post(font: &FontRef, n: u16, r: &mut Report) {
    let post = match font.post() {
        Ok(p) => p,
        Err(e) => {
            r.err("MF091", format!("post does not parse: {e}"));
            return;
        }
    };
    if post.version().to_major_minor().0 != 2 {
        return; // format 3: no glyph names to check
    }
    if post.num_names() != n as usize {
        r.err("MF095", format!("post lists {} glyph names but maxp.numGlyphs is {n}", post.num_names()));
    }
    let mut seen = std::collections::HashSet::new();
    let (mut invalid, mut dup) = (Vec::new(), Vec::new());
    for gid in 0..n.min(post.num_names().min(u16::MAX as usize) as u16) {
        match post.glyph_name(read_fonts::types::GlyphId16::new(gid)) {
            None => invalid.push(format!("gid {gid} (unreadable)")),
            Some(name) => {
                if gid == 0 && name != ".notdef" {
                    r.err("MF094", format!("glyph 0 is `{name}`, it must be .notdef"));
                }
                if !valid_glyph_name(name) {
                    invalid.push(name.to_string());
                }
                if !seen.insert(name) {
                    dup.push(name.to_string());
                }
            }
        }
    }
    if !invalid.is_empty() {
        r.warn("MF099", format!("{} invalid post glyph name(s), e.g. `{}`", invalid.len(), invalid[0]));
    }
    if !dup.is_empty() {
        r.warn("MF099", format!("{} duplicate post glyph name(s), e.g. `{}`", dup.len(), dup[0]));
    }
}

fn check_name(font: &FontRef, r: &mut Report) {
    let name = match font.name() {
        Ok(n) => n,
        Err(e) => {
            r.err("MF091", format!("name does not parse: {e}"));
            return;
        }
    };
    for (plat, enc, lang, label) in [(3u16, 1u16, 0x409u16, "Windows (3,1,0x409)"), (1, 0, 0, "Macintosh (1,0,0)")] {
        for id in 1u16..=6 {
            let found = name.name_record().iter().find(|rec| {
                rec.platform_id() == plat
                    && rec.encoding_id() == enc
                    && rec.language_id() == lang
                    && rec.name_id().to_u16() == id
            });
            let text = found.and_then(|rec| rec.string(name.string_data()).ok()).map(|s| s.to_string());
            match text {
                None => r.err("MF097", format!("name ID {id} is missing for {label}")),
                Some(t) if t.trim().is_empty() => r.err("MF097", format!("name ID {id} is empty for {label}")),
                Some(t) if id == 6 => {
                    let ok = t.len() <= 63 && t.bytes().all(|b| b.is_ascii_graphic() && !b"[](){}<>/%".contains(&b));
                    if !ok {
                        r.warn(
                            "MF097",
                            format!("PostScript name `{t}` is not valid (<= 63 printable ASCII, no spaces/delimiters)"),
                        );
                    }
                }
                Some(_) => {}
            }
        }
    }
}

/// Italic consistency (`MF147`-`MF149`): the angle, the style bits, the caret and the style name all
/// have to tell the same story, or Windows / macOS / Word pair the family wrongly.
fn check_italic(font: &FontRef, r: &mut Report) {
    use read_fonts::tables::head::MacStyle;
    let (Ok(os2), Ok(head), Ok(post)) = (font.os2(), font.head(), font.post()) else { return };
    let sel = os2.fs_selection();
    let sel_italic = sel.contains(SelectionFlags::ITALIC) || sel.contains(SelectionFlags::OBLIQUE);
    let mac_italic = head.mac_style().contains(MacStyle::ITALIC);
    let angle = post.italic_angle().to_f64();
    if sel_italic != mac_italic {
        r.warn(
            "MF147",
            format!(
                "the italic bit is {} in OS/2.fsSelection but {} in head.macStyle (post.italicAngle is {angle})",
                if sel_italic { "set" } else { "clear" },
                if mac_italic { "set" } else { "clear" }
            ),
        );
    }
    if sel.contains(SelectionFlags::ITALIC) && sel.contains(SelectionFlags::REGULAR) {
        r.warn("MF148", "OS/2.fsSelection has both ITALIC and REGULAR set");
    }
    if let Ok(name) = font.name() {
        let text = |id: u16| {
            name.name_record()
                .iter()
                .find(|rec| rec.platform_id() == 3 && rec.name_id().to_u16() == id)
                .and_then(|rec| rec.string(name.string_data()).ok())
                .map(|s| s.to_string())
        };
        let style = text(17).or_else(|| text(2));
        if let Some(style) = style {
            let says =
                style.split_whitespace().any(|t| t.eq_ignore_ascii_case("italic") || t.eq_ignore_ascii_case("oblique"));
            if says != sel_italic {
                r.warn(
                    "MF148",
                    format!(
                        "the style name `{style}` {} italic but the OS/2.fsSelection italic bit is {}",
                        if says { "says" } else { "does not say" },
                        if sel_italic { "set" } else { "clear" }
                    ),
                );
            }
        }
    }
    if let Ok(hhea) = font.hhea() {
        let (rise, run) = (f64::from(hhea.caret_slope_rise()), f64::from(hhea.caret_slope_run()));
        let caret = if rise == 0.0 { 0.0 } else { -(run / rise).atan().to_degrees() };
        if (caret - angle).abs() > 1.0 {
            r.warn(
                "MF149",
                format!(
                    "hhea caret slope ({rise}/{run}, about {caret:.1} degrees) does not match post.italicAngle {angle}"
                ),
            );
        }
    }
}

fn check_os2(font: &FontRef, r: &mut Report) {
    let Ok(os2) = font.os2() else { return };
    if !(1..=1000).contains(&os2.us_weight_class()) {
        r.err("MF098", format!("OS/2.usWeightClass {} is outside 1..=1000", os2.us_weight_class()));
    }
    if !(1..=9).contains(&os2.us_width_class()) {
        r.err("MF098", format!("OS/2.usWidthClass {} is outside 1..=9", os2.us_width_class()));
    }
    if os2.fs_type() != 0 {
        r.warn("MF098", format!("OS/2.fsType is {:#06x}; embedding is restricted", os2.fs_type()));
    }
    let id = os2.ach_vend_id();
    if !id.to_be_bytes().iter().all(|b| (0x20..=0x7E).contains(b)) {
        r.err("MF098", "OS/2.achVendID is not 4 printable ASCII characters");
    }
}

// ---------------------------------------------------------------------------------------------
// Glyph level checks
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct PathPen(BezPath);

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0 as f64, cy0 as f64), (x as f64, y as f64));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0 as f64, cy0 as f64), (cx1 as f64, cy1 as f64), (x as f64, y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

/// glyf glyphs store `xMin` exactly, so lsb must equal it. CFF stores no box, so compare with the
/// tight outline box instead and allow one unit for integer rounding of curve control points.
fn lsb_matches(lsb: i16, has_glyf_header: bool, tight: Option<kurbo::Rect>, x_min: i16) -> bool {
    match (has_glyf_header, tight) {
        (false, Some(t)) => (f64::from(lsb) - t.x0).abs() <= 1.0,
        _ => lsb == x_min,
    }
}

fn check_glyphs(font: &FontRef, kind: Kind, n: u16, head: &read_fonts::tables::head::Head, r: &mut Report) {
    let outlines = font.outline_glyphs();
    let hmtx = font.hmtx().ok();
    let head_box = GlyphBounds { x_min: head.x_min(), y_min: head.y_min(), x_max: head.x_max(), y_max: head.y_max() };
    let lsb_at_x0 = head.flags().contains(read_fonts::tables::head::Flags::LSB_AT_X_0);

    // TrueType specifics
    let loca = if kind == Kind::TrueType { font.loca(head.index_to_loc_format() == 1).ok() } else { None };
    let glyf = if kind == Kind::TrueType { font.glyf().ok() } else { None };
    if kind == Kind::TrueType {
        match (&loca, &glyf) {
            (Some(loca), Some(glyf)) => {
                if loca.len() != n as usize {
                    r.err("MF095", format!("loca has {} entries, expected {n}", loca.len()));
                }
                if !loca.all_offsets_are_ascending() {
                    r.err("MF095", "loca offsets are not ascending");
                }
                let last = loca.get_raw(n as usize).unwrap_or(0) as usize;
                if last > glyf.offset_data().len() {
                    r.err("MF095", format!("loca ends at {last} but glyf is only {} bytes", glyf.offset_data().len()));
                }
            }
            _ => r.err("MF091", "glyf/loca do not parse"),
        }
    }

    let (mut max_win_ascent, mut max_win_descent) = (0f64, 0f64);
    let (mut out_of_head, mut lsb_mismatch, mut header_mismatch) = (Vec::new(), Vec::new(), Vec::new());
    let (mut max_points, mut max_contours) = (0usize, 0usize);
    for gid in 0..n {
        let id = GlyphId::new(gid as u32);
        // Tight geometric bounds, whatever the outline format.
        let mut tight: Option<kurbo::Rect> = None;
        if let Some(og) = outlines.get(id) {
            let mut pen = PathPen::default();
            if og.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen).is_ok()
                && !pen.0.elements().is_empty()
            {
                tight = Some(pen.0.bounding_box());
            }
        }
        // glyf header
        let mut header: Option<GlyphBounds> = None;
        if let (Some(loca), Some(glyf)) = (&loca, &glyf) {
            match loca.get_glyf(id, glyf) {
                Ok(Some(g)) => {
                    let (x0, y0, x1, y1) = match &g {
                        GlyfGlyph::Simple(s) => {
                            max_points = max_points.max(s.num_points());
                            max_contours = max_contours.max(s.end_pts_of_contours().len());
                            (s.x_min(), s.y_min(), s.x_max(), s.y_max())
                        }
                        GlyfGlyph::Composite(c) => (c.x_min(), c.y_min(), c.x_max(), c.y_max()),
                    };
                    header = Some(GlyphBounds { x_min: x0, y_min: y0, x_max: x1, y_max: y1 });
                    if let Some(t) = tight {
                        let eps = 0.51;
                        if t.x0 < x0 as f64 - eps
                            || t.y0 < y0 as f64 - eps
                            || t.x1 > x1 as f64 + eps
                            || t.y1 > y1 as f64 + eps
                        {
                            header_mismatch.push(gid);
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => r.err("MF095", format!("glyph {gid} cannot be read from glyf/loca: {e}")),
            }
        }
        let bounds = header.or_else(|| {
            // Same epsilon as the writer's `outline_bounds`: a curve extremum that evaluates to
            // 1094.0000000001 is not a unit outside a box that ends at 1094.
            tight.map(|t| GlyphBounds {
                x_min: (t.x0 + 1e-6).floor() as i16,
                y_min: (t.y0 + 1e-6).floor() as i16,
                x_max: (t.x1 - 1e-6).ceil() as i16,
                y_max: (t.y1 - 1e-6).ceil() as i16,
            })
        });
        let Some(b) = bounds else { continue };
        max_win_ascent = max_win_ascent.max(b.y_max as f64);
        max_win_descent = max_win_descent.max(-(b.y_min as f64));
        if b.x_min < head_box.x_min || b.y_min < head_box.y_min || b.x_max > head_box.x_max || b.y_max > head_box.y_max
        {
            out_of_head.push(gid);
        }
        if let Some(h) = &hmtx
            && let Some(lsb) = h.side_bearing(id)
            && lsb_at_x0
            && !lsb_matches(lsb, header.is_some(), tight, b.x_min)
        {
            lsb_mismatch.push(gid);
        }
    }
    let show = |v: &[u16]| v.iter().take(5).map(u16::to_string).collect::<Vec<_>>().join(", ");
    if !out_of_head.is_empty() {
        r.err(
            "MF096",
            format!("{} glyph(s) extend beyond the head bounding box (gids {})", out_of_head.len(), show(&out_of_head)),
        );
    }
    if !header_mismatch.is_empty() {
        r.warn(
            "MF096",
            format!(
                "{} glyph(s) have outlines outside their glyf header box (gids {})",
                header_mismatch.len(),
                show(&header_mismatch)
            ),
        );
    }
    if !lsb_mismatch.is_empty() {
        r.warn(
            "MF096",
            format!(
                "{} glyph(s) have an hmtx left side bearing different from xMin (gids {})",
                lsb_mismatch.len(),
                show(&lsb_mismatch)
            ),
        );
    }
    if let Ok(os2) = font.os2()
        && ((os2.us_win_ascent() as f64) < max_win_ascent || (os2.us_win_descent() as f64) < max_win_descent)
    {
        r.warn(
            "MF096",
            format!(
                "OS/2 usWinAscent/usWinDescent ({}/{}) are smaller than the glyph extents ({}/{}); glyphs may clip on Windows",
                os2.us_win_ascent(),
                os2.us_win_descent(),
                max_win_ascent,
                max_win_descent
            ),
        );
    }
    if kind == Kind::TrueType
        && let Ok(maxp) = font.maxp()
    {
        let (mp, mc) = (maxp.max_points().unwrap_or(0) as usize, maxp.max_contours().unwrap_or(0) as usize);
        if mp < max_points || mc < max_contours {
            r.err(
                "MF095",
                format!("maxp maxPoints/maxContours ({mp}/{mc}) are below the actual glyph maxima ({max_points}/{max_contours})"),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Kerning: GPOS pair adjustment + legacy kern (MF100-MF103)
// ---------------------------------------------------------------------------------------------

fn check_kerning(font: &FontRef, n: u16, r: &mut Report) {
    if font.table_data(Tag::new(b"GPOS")).is_some() {
        check_gpos(font, n, r);
    }
    if let Some(kern) = font.table_data(Tag::new(b"kern")) {
        check_legacy_kern(kern.as_bytes(), n, r);
    }
}

fn check_gpos(font: &FontRef, n: u16, r: &mut Report) {
    use read_fonts::tables::gpos::{ExtensionSubtable, PairPos, PositionLookup};
    let gpos = match font.gpos() {
        Ok(g) => g,
        Err(e) => {
            r.err("MF100", format!("GPOS does not parse: {e}"));
            return;
        }
    };
    let (Ok(scripts), Ok(features), Ok(lookups)) = (gpos.script_list(), gpos.feature_list(), gpos.lookup_list()) else {
        r.err("MF100", "GPOS script/feature/lookup list does not parse");
        return;
    };
    let lookup_count = lookups.lookup_count();
    for rec in features.feature_records() {
        match rec.feature(features.offset_data()) {
            Ok(f) => {
                if f.lookup_list_indices().iter().any(|i| i.get() >= lookup_count) {
                    r.err("MF100", format!("GPOS feature `{}` references a missing lookup", rec.feature_tag()));
                }
            }
            Err(e) => r.err("MF100", format!("GPOS feature `{}` does not parse: {e}", rec.feature_tag())),
        }
    }
    let feature_count = features.feature_count();
    for rec in scripts.script_records() {
        let Ok(script) = rec.script(scripts.offset_data()) else {
            r.err("MF100", format!("GPOS script `{}` does not parse", rec.script_tag()));
            continue;
        };
        let default = script.default_lang_sys().and_then(Result::ok);
        let others = script.lang_sys_records().iter().filter_map(|l| l.lang_sys(script.offset_data()).ok());
        for ls in default.into_iter().chain(others) {
            if ls.feature_indices().iter().any(|i| i.get() >= feature_count) {
                r.err("MF100", format!("GPOS script `{}` references a missing feature", rec.script_tag()));
            }
        }
    }
    let ids = |what: &str, glyph: u32, r: &mut Report| {
        if glyph >= n as u32 {
            r.err("MF101", format!("GPOS {what} glyph id {glyph} is >= numGlyphs {n}"));
            return false;
        }
        true
    };
    for li in 0..lookup_count {
        let Ok(lookup) = lookups.lookups().get(li as usize) else {
            r.err("MF100", format!("GPOS lookup {li} does not parse"));
            continue;
        };
        let mut pair_subs: Vec<Result<PairPos, read_fonts::ReadError>> = Vec::new();
        match lookup {
            PositionLookup::Pair(l) => pair_subs.extend(l.subtables().iter()),
            PositionLookup::Extension(l) => {
                for s in l.subtables().iter() {
                    match s {
                        Ok(ExtensionSubtable::Pair(e)) => pair_subs.push(e.extension()),
                        Ok(_) => {}
                        Err(e) => pair_subs.push(Err(e)),
                    }
                }
            }
            _ => {}
        }
        for sub in pair_subs {
            let sub = match sub {
                Ok(s) => s,
                Err(e) => {
                    r.err("MF100", format!("GPOS lookup {li}: PairPos subtable does not parse: {e}"));
                    continue;
                }
            };
            match sub {
                PairPos::Format1(f) => {
                    let Ok(cov) = f.coverage() else {
                        r.err("MF102", format!("GPOS lookup {li}: PairPos coverage does not parse"));
                        continue;
                    };
                    let glyphs: Vec<u32> = cov.iter().map(|g| g.to_u32()).collect();
                    if glyphs.windows(2).any(|w| w[0] >= w[1]) {
                        r.err("MF102", format!("GPOS lookup {li}: coverage glyphs are not strictly ascending"));
                    }
                    if glyphs.len() != f.pair_set_count() as usize {
                        r.err(
                            "MF102",
                            format!(
                                "GPOS lookup {li}: coverage has {} glyphs but pairSetCount is {}",
                                glyphs.len(),
                                f.pair_set_count()
                            ),
                        );
                    }
                    for (i, g) in glyphs.iter().enumerate() {
                        ids("first", *g, r);
                        match f.pair_sets().get(i) {
                            Ok(set) => {
                                let mut prev: Option<u16> = None;
                                for rec in set.pair_value_records().iter() {
                                    let Ok(rec) = rec else {
                                        r.err("MF100", format!("GPOS lookup {li}: PairSet {i} does not parse"));
                                        break;
                                    };
                                    let second = rec.second_glyph().to_u16();
                                    ids("second", second as u32, r);
                                    if prev.is_some_and(|p| p >= second) {
                                        r.err(
                                            "MF102",
                                            format!("GPOS lookup {li}: PairSet {i} is not sorted by second glyph"),
                                        );
                                    }
                                    prev = Some(second);
                                }
                            }
                            Err(e) => r.err("MF100", format!("GPOS lookup {li}: PairSet {i} does not parse: {e}")),
                        }
                    }
                }
                PairPos::Format2(f) => {
                    let (Ok(cov), Ok(cd1), Ok(cd2)) = (f.coverage(), f.class_def1(), f.class_def2()) else {
                        r.err("MF102", format!("GPOS lookup {li}: PairPos format 2 coverage/classDef does not parse"));
                        continue;
                    };
                    let glyphs: Vec<u32> = cov.iter().map(|g| g.to_u32()).collect();
                    if glyphs.windows(2).any(|w| w[0] >= w[1]) {
                        r.err("MF102", format!("GPOS lookup {li}: coverage glyphs are not strictly ascending"));
                    }
                    for g in &glyphs {
                        ids("first", *g, r);
                    }
                    let (n1, n2) = (f.class1_count() as u32, f.class2_count() as u32);
                    for (name, cd, count) in [("classDef1", &cd1, n1), ("classDef2", &cd2, n2)] {
                        let mut prev: Option<u32> = None;
                        for (g, c) in cd.iter() {
                            ids(name, g.to_u32(), r);
                            if c >= count {
                                r.err("MF102", format!("GPOS lookup {li}: {name} class {c} >= class count {count}"));
                            }
                            if prev.is_some_and(|p| p >= g.to_u32()) {
                                r.err("MF102", format!("GPOS lookup {li}: {name} glyphs are not strictly ascending"));
                            }
                            prev = Some(g.to_u32());
                        }
                    }
                    if f.class1_records().iter().count() != n1 as usize {
                        r.err("MF102", format!("GPOS lookup {li}: class matrix is shorter than class1Count"));
                    }
                }
                _ => {}
            }
        }
    }
}

fn check_legacy_kern(d: &[u8], n: u16, r: &mut Report) {
    let be = |o: usize| d.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let (Some(version), Some(tables)) = (be(0), be(2)) else {
        r.err("MF103", "kern table is shorter than its header");
        return;
    };
    if version != 0 {
        r.err("MF103", format!("kern table version {version} is not 0"));
        return;
    }
    let mut pos = 4usize;
    for t in 0..tables {
        let (Some(sub_version), Some(length), Some(coverage)) = (be(pos), be(pos + 2), be(pos + 4)) else {
            r.err("MF103", format!("kern subtable {t} is truncated"));
            return;
        };
        let length = length as usize;
        if sub_version != 0 || length < 6 || pos + length > d.len() {
            r.err("MF103", format!("kern subtable {t} has an invalid version/length"));
            return;
        }
        if coverage >> 8 == 0 {
            let Some(count) = be(pos + 6).map(usize::from) else {
                r.err("MF103", format!("kern subtable {t} is truncated"));
                return;
            };
            if 14 + 6 * count > length {
                r.err("MF103", format!("kern subtable {t}: {count} pairs do not fit its length {length}"));
                return;
            }
            let (sr, es, rs) = (
                be(pos + 8).unwrap_or(0) as usize,
                be(pos + 10).unwrap_or(0) as u32,
                be(pos + 12).unwrap_or(0) as usize,
            );
            let want_es = if count == 0 { 0 } else { count.ilog2() };
            if es != want_es || sr != if count == 0 { 0 } else { 6 * (1usize << want_es) } || rs != 6 * count - sr {
                r.err("MF103", format!("kern subtable {t}: searchRange/entrySelector/rangeShift are wrong"));
            }
            let mut prev: Option<u32> = None;
            for i in 0..count {
                let o = pos + 14 + 6 * i;
                let (l, rt) = (be(o).unwrap_or(0), be(o + 2).unwrap_or(0));
                if l >= n || rt >= n {
                    r.err("MF101", format!("kern pair ({l}, {rt}) references a glyph >= numGlyphs {n}"));
                    break;
                }
                let key = (l as u32) << 16 | rt as u32;
                if prev.is_some_and(|p| p >= key) {
                    r.err("MF103", format!("kern subtable {t} pairs are not sorted by (left, right)"));
                    break;
                }
                prev = Some(key);
            }
        }
        pos += length;
    }
}
