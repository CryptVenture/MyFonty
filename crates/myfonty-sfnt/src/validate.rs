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

struct Report(Vec<Diagnostic>);

impl Report {
    fn err(&mut self, code: &str, msg: impl Into<String>) {
        self.0.push(Diagnostic::error(code, msg));
    }
    fn warn(&mut self, code: &str, msg: impl Into<String>) {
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
        if let Some(h) = &head {
            check_glyphs(&font, kind, n, h, &mut r);
        }
    }
    check_name(&font, &mut r);
    check_os2(&font, &mut r);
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
            tight.map(|t| GlyphBounds {
                x_min: t.x0.floor() as i16,
                y_min: t.y0.floor() as i16,
                x_max: t.x1.ceil() as i16,
                y_max: t.y1.ceil() as i16,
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
