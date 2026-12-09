//! Independent verification of generated fonts. Nothing here uses the writers' own code:
//! files are re-read with `skrifa`/`read-fonts` and with a tiny hand-rolled sfnt/WOFF parser.

use std::collections::BTreeMap;
use std::io::Read;

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::{TableProvider, types::Tag};
use skrifa::string::StringId;
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// Axis-aligned bounds in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x_min: f32,
    pub y_min: f32,
    pub x_max: f32,
    pub y_max: f32,
}

impl Bounds {
    pub fn width(&self) -> f32 {
        self.x_max - self.x_min
    }
    pub fn height(&self) -> f32 {
        self.y_max - self.y_min
    }
}

#[derive(Default)]
struct BoundsPen {
    b: Option<Bounds>,
    contours: usize,
}

impl BoundsPen {
    fn add(&mut self, x: f32, y: f32) {
        self.b = Some(match self.b {
            None => Bounds { x_min: x, y_min: y, x_max: x, y_max: y },
            Some(b) => {
                Bounds { x_min: b.x_min.min(x), y_min: b.y_min.min(y), x_max: b.x_max.max(x), y_max: b.y_max.max(y) }
            }
        });
    }
}

impl OutlinePen for BoundsPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours += 1;
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.add(cx0, cy0);
        self.add(x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.add(cx0, cy0);
        self.add(cx1, cy1);
        self.add(x, y);
    }
    fn close(&mut self) {}
}

/// Parsed view of one sfnt (TTF or OTF) with convenience accessors in font units.
pub struct Sfnt<'a> {
    pub bytes: &'a [u8],
    pub font: FontRef<'a>,
}

impl<'a> Sfnt<'a> {
    pub fn parse(bytes: &'a [u8]) -> Self {
        let font = FontRef::new(bytes).unwrap_or_else(|e| panic!("font does not parse: {e}"));
        Self { bytes, font }
    }

    pub fn num_glyphs(&self) -> u16 {
        self.font.maxp().expect("maxp").num_glyphs()
    }

    pub fn units_per_em(&self) -> u16 {
        self.font.head().expect("head").units_per_em()
    }

    pub fn gid(&self, c: char) -> Option<GlyphId> {
        self.font.charmap().map(c).filter(|g| g.to_u32() != 0)
    }

    pub fn advance(&self, gid: GlyphId) -> f32 {
        self.font
            .glyph_metrics(Size::unscaled(), LocationRef::default())
            .advance_width(gid)
            .unwrap_or_else(|| panic!("no advance for {gid:?}"))
    }

    /// Control-box bounds of the glyph outline (`None` for empty glyphs like space).
    pub fn bounds(&self, gid: GlyphId) -> Option<Bounds> {
        let outlines = self.font.outline_glyphs();
        let glyph = outlines.get(gid)?;
        let mut pen = BoundsPen::default();
        glyph
            .draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen)
            .unwrap_or_else(|e| panic!("outline of {gid:?} does not draw: {e:?}"));
        pen.b
    }

    pub fn bounds_of(&self, c: char) -> Bounds {
        let gid = self.gid(c).unwrap_or_else(|| panic!("U+{:04X} is not in the cmap", c as u32));
        self.bounds(gid).unwrap_or_else(|| panic!("U+{:04X} has no outline", c as u32))
    }

    pub fn gid_by_name(&self, name: &str) -> Option<GlyphId> {
        self.font.glyph_names().iter().find(|(_, n)| n.as_str() == name).map(|(g, _)| g)
    }

    /// Every `(codepoint, glyph)` pair of the cmap.
    pub fn mappings(&self) -> Vec<(u32, GlyphId)> {
        self.font.charmap().mappings().collect()
    }

    pub fn mapped_glyphs(&self) -> std::collections::BTreeSet<GlyphId> {
        self.mappings().into_iter().map(|(_, g)| g).collect()
    }

    pub fn glyph_names(&self) -> Vec<String> {
        self.font.glyph_names().iter().map(|(_, n)| n.as_str().to_string()).collect()
    }

    pub fn family_name(&self) -> Option<String> {
        self.font.localized_strings(StringId::FAMILY_NAME).next().map(|s| s.to_string())
    }

    pub fn has_table(&self, tag: &[u8; 4]) -> bool {
        self.font.table_data(Tag::new(tag)).is_some()
    }

    pub fn gsub_features(&self) -> Vec<String> {
        let Ok(gsub) = self.font.gsub() else { return Vec::new() };
        let Ok(list) = gsub.feature_list() else { return Vec::new() };
        list.feature_records().iter().map(|r| r.feature_tag().to_string()).collect()
    }

    /// Feature tags of the GPOS table (empty without one).
    pub fn gpos_features(&self) -> Vec<String> {
        let Ok(gpos) = self.font.gpos() else { return Vec::new() };
        let Ok(list) = gpos.feature_list() else { return Vec::new() };
        list.feature_records().iter().map(|r| r.feature_tag().to_string()).collect()
    }

    /// Number of lookups in GPOS that a `kern` feature points to (0 without `kern`).
    pub fn kern_lookup_count(&self) -> usize {
        let Ok(gpos) = self.font.gpos() else { return 0 };
        let (Ok(features), Ok(_)) = (gpos.feature_list(), gpos.lookup_list()) else { return 0 };
        let mut lookups = std::collections::BTreeSet::new();
        for rec in features.feature_records() {
            if rec.feature_tag() != Tag::new(b"kern") {
                continue;
            }
            if let Ok(f) = rec.feature(features.offset_data()) {
                lookups.extend(f.lookup_list_indices().iter().map(|i| i.get()));
            }
        }
        lookups.len()
    }

    /// Structural and metric invariants every font from MyFonty must satisfy.
    ///
    /// `expected_glyphs` is the glyph count the build report states.
    pub fn assert_sane(&self, expected_glyphs: usize) {
        let upem = self.units_per_em() as f32;
        assert!((16..=16384).contains(&(upem as u32)), "unitsPerEm {upem} out of range");
        assert_eq!(self.num_glyphs() as usize, expected_glyphs, "maxp.numGlyphs != report.glyph_count");
        assert!(self.num_glyphs() >= 2, "a font needs .notdef and at least one glyph");

        // Metrics are monotonic and consistent.
        let hhea = self.font.hhea().expect("hhea");
        let (hasc, hdesc) = (hhea.ascender().to_i16() as i32, hhea.descender().to_i16() as i32);
        assert!(hasc > 0, "hhea.ascender must be positive, got {hasc}");
        assert!(hdesc < 0, "hhea.descender must be negative, got {hdesc}");
        assert!(hhea.number_of_h_metrics() >= 1 && hhea.number_of_h_metrics() <= self.num_glyphs());
        let os2 = self.font.os2().expect("OS/2");
        assert!(os2.us_win_ascent() as i32 >= hasc.min(os2.s_typo_ascender() as i32).max(1));
        assert!(
            os2.s_typo_ascender() as i32 > os2.s_typo_descender() as i32,
            "typo ascender must exceed typo descender"
        );
        if let (Some(cap), Some(xh)) = (os2.s_cap_height(), os2.sx_height()) {
            assert!(xh > 0 && cap >= xh, "sxHeight {xh} must be positive and <= sCapHeight {cap}");
            assert!(cap as i32 <= os2.us_win_ascent() as i32, "cap height exceeds winAscent");
        }

        // Every glyph: sane advance, bounds inside head bbox, bounds inside win metrics.
        let head = self.font.head().expect("head");
        let (hx0, hy0, hx1, hy1) = (head.x_min() as f32, head.y_min() as f32, head.x_max() as f32, head.y_max() as f32);
        let mut outlines = 0usize;
        for g in 0..self.num_glyphs() {
            let gid = GlyphId::new(g as u32);
            let adv = self.advance(gid);
            assert!((0.0..=upem * 4.0).contains(&adv), "glyph {g}: advance {adv} out of range");
            if let Some(b) = self.bounds(gid) {
                outlines += 1;
                assert!(b.x_min.is_finite() && b.y_max.is_finite());
                assert!(b.width() >= 0.0 && b.height() >= 0.0);
                assert!(
                    b.y_max <= os2.us_win_ascent() as f32 + 1.0,
                    "glyph {g}: yMax {} clipped by winAscent {}",
                    b.y_max,
                    os2.us_win_ascent()
                );
                assert!(
                    -b.y_min <= os2.us_win_descent() as f32 + 1.0,
                    "glyph {g}: yMin {} clipped by winDescent {}",
                    b.y_min,
                    os2.us_win_descent()
                );
                // head bbox must contain every outline (CFF writers compute it from the charstrings).
                let tol = 1.5;
                assert!(
                    b.x_min >= hx0 - tol && b.x_max <= hx1 + tol && b.y_min >= hy0 - tol && b.y_max <= hy1 + tol,
                    "glyph {g}: bounds {b:?} outside head bbox ({hx0},{hy0},{hx1},{hy1})"
                );
                assert!(
                    b.x_max - b.x_min <= upem * 3.0 && b.y_max - b.y_min <= upem * 3.0,
                    "glyph {g}: absurd size {b:?}"
                );
            }
        }
        assert!(outlines >= 1, "font has no outlines at all");

        // cmap must never point past the glyph array.
        for (cp, gid) in self.font.charmap().mappings() {
            assert!(gid.to_u32() < self.num_glyphs() as u32, "cmap U+{cp:04X} -> gid {} >= numGlyphs", gid.to_u32());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Raw table directory (for checksums and WOFF comparison)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TableRecord {
    pub tag: [u8; 4],
    pub checksum: u32,
    pub offset: usize,
    pub length: usize,
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}
fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes(b[at..at + 2].try_into().unwrap())
}

pub fn table_records(sfnt: &[u8]) -> Vec<TableRecord> {
    assert!(sfnt.len() >= 12, "sfnt too short");
    let n = be16(sfnt, 4) as usize;
    (0..n)
        .map(|i| {
            let r = 12 + i * 16;
            TableRecord {
                tag: sfnt[r..r + 4].try_into().unwrap(),
                checksum: be32(sfnt, r + 4),
                offset: be32(sfnt, r + 8) as usize,
                length: be32(sfnt, r + 12) as usize,
            }
        })
        .collect()
}

pub fn table_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in data.chunks(4) {
        let mut w = [0u8; 4];
        w[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(w));
    }
    sum
}

pub fn tag_str(tag: &[u8; 4]) -> String {
    String::from_utf8_lossy(tag).into_owned()
}

/// Validate the sfnt container: sorted unique tags, 4-byte aligned offsets, correct table
/// checksums and `head.checkSumAdjustment`.
pub fn assert_container_valid(sfnt: &[u8]) {
    let version = be32(sfnt, 0);
    assert!(version == 0x0001_0000 || version == 0x4F54_544F, "bad sfnt version {version:#x}");
    let recs = table_records(sfnt);
    let n = recs.len() as u16;
    let entry_selector = (15 - n.leading_zeros()) as u16;
    let search_range = (1u16 << entry_selector) * 16;
    assert_eq!(be16(sfnt, 6), search_range, "searchRange");
    assert_eq!(be16(sfnt, 8), entry_selector, "entrySelector");
    assert_eq!(be16(sfnt, 10), n * 16 - search_range, "rangeShift");
    for w in recs.windows(2) {
        assert!(w[0].tag < w[1].tag, "tables not strictly sorted: {} / {}", tag_str(&w[0].tag), tag_str(&w[1].tag));
    }
    for r in &recs {
        assert_eq!(r.offset % 4, 0, "table {} not 4-byte aligned", tag_str(&r.tag));
        assert!(r.offset + r.length <= sfnt.len(), "table {} runs past EOF", tag_str(&r.tag));
        let mut data = sfnt[r.offset..r.offset + r.length].to_vec();
        if &r.tag == b"head" {
            data[8..12].fill(0); // checkSumAdjustment is zeroed for the table checksum
        }
        assert_eq!(table_checksum(&data), r.checksum, "bad checksum for table {}", tag_str(&r.tag));
    }
    assert_eq!(
        table_checksum(sfnt),
        0xB1B0_AFBA,
        "head.checkSumAdjustment does not make the whole-file checksum 0xB1B0AFBA"
    );
}

/// Table name -> bytes (as stored, without padding).
pub fn tables(sfnt: &[u8]) -> BTreeMap<String, Vec<u8>> {
    table_records(sfnt).into_iter().map(|r| (tag_str(&r.tag), sfnt[r.offset..r.offset + r.length].to_vec())).collect()
}

// ---------------------------------------------------------------------------------------------
// WOFF 1.0 decoder (pure Rust, zlib via flate2)
// ---------------------------------------------------------------------------------------------

/// Decode a WOFF 1.0 file into `(flavor, tables)`; asserts the header is self-consistent.
pub fn decode_woff(woff: &[u8]) -> (u32, BTreeMap<String, Vec<u8>>) {
    assert_eq!(&woff[0..4], b"wOFF", "WOFF signature");
    let flavor = be32(woff, 4);
    assert_eq!(be32(woff, 8) as usize, woff.len(), "WOFF header length != file length");
    let n = be16(woff, 12) as usize;
    let total_sfnt = be32(woff, 16) as usize;
    let mut out = BTreeMap::new();
    let mut sfnt_size = 12 + 16 * n;
    for i in 0..n {
        let r = 44 + i * 20;
        let tag: [u8; 4] = woff[r..r + 4].try_into().unwrap();
        let (off, comp, orig) = (be32(woff, r + 4) as usize, be32(woff, r + 8) as usize, be32(woff, r + 12) as usize);
        let orig_sum = be32(woff, r + 16);
        assert_eq!(off % 4, 0, "WOFF table offset alignment");
        let raw = &woff[off..off + comp];
        let data = if comp < orig {
            let mut d = Vec::with_capacity(orig);
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut d).expect("zlib stream");
            d
        } else {
            assert_eq!(comp, orig, "compLength > origLength");
            raw.to_vec()
        };
        assert_eq!(data.len(), orig, "table {} decoded length", tag_str(&tag));
        if &tag != b"head" {
            assert_eq!(table_checksum(&data), orig_sum, "WOFF origChecksum for {}", tag_str(&tag));
        }
        sfnt_size += (orig + 3) & !3;
        out.insert(tag_str(&tag), data);
    }
    assert_eq!(sfnt_size, total_sfnt, "WOFF totalSfntSize");
    (flavor, out)
}

// ---------------------------------------------------------------------------------------------
// Other formats: light structural checks
// ---------------------------------------------------------------------------------------------

/// WOFF2 header: signature, flavor, declared length, table count, totalSfntSize sanity.
pub fn assert_woff2_header(woff2: &[u8], expected_flavor: u32) {
    assert_eq!(&woff2[0..4], b"wOF2", "WOFF2 signature");
    assert_eq!(be32(woff2, 4), expected_flavor, "WOFF2 flavor");
    assert_eq!(be32(woff2, 8) as usize, woff2.len(), "WOFF2 length field != file length");
    assert!(be16(woff2, 12) >= 8, "WOFF2 should carry at least the required tables");
    assert!(be32(woff2, 16) as usize > 0, "WOFF2 totalSfntSize");
}

/// EOT header: `EOTSize` equals the file length and the magic number is present.
pub fn assert_eot_header(eot: &[u8], ttf: &[u8]) {
    let size = u32::from_le_bytes(eot[0..4].try_into().unwrap()) as usize;
    let font_size = u32::from_le_bytes(eot[4..8].try_into().unwrap()) as usize;
    let magic = u16::from_le_bytes(eot[34..36].try_into().unwrap());
    assert_eq!(size, eot.len(), "EOTSize != file length");
    assert_eq!(magic, 0x504C, "EOT magic number");
    assert_eq!(font_size, ttf.len(), "EOT FontDataSize != embedded TTF size");
    assert!(eot.ends_with(ttf), "uncompressed EOT must end with the TTF bytes");
}
