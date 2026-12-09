//! Synthetic SVG glyph folders.
//!
//! Everything is drawn with a handful of primitives (rectangles, ellipses, a ring, a triangle and
//! one stroked glyph) in a 100-unit design em, so the files are tiny, deterministic and free of any
//! third-party license. Two layouts are generated from the same design table:
//!
//! * [`Layout::Tight`]: every SVG has a viewBox cropped to its ink, like exports from design tools
//!   that "crop to artwork". The baseline has to be recovered by the importer.
//! * [`Layout::Frame`]: every SVG shares one `0 0 100 100` artboard with the baseline at y = 80.
//!
//! Design metrics (em = 100): cap height 60, x-height 42, ascender 64, descender 18, round
//! overshoot 1.

use std::fs;
use std::path::Path;

/// Cap height of the synthetic design, in design units.
pub const CAP: f32 = 60.0;
/// x-height of the synthetic design, in design units.
pub const XH: f32 = 42.0;
/// Descender depth of the synthetic design, in design units.
pub const DESC: f32 = 18.0;
/// Baseline position inside the shared 100x100 artboard.
pub const FRAME_BASELINE_Y: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Tight,
    Frame,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Rect,
    Ellipse,
    Ring,
    Triangle,
    /// Two crossing butt-capped strokes (tests stroke-to-fill conversion).
    Plus,
}

/// Geometry of one design glyph. `below` is how far the ink bottom sits below the baseline
/// (negative = floating above it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    pub w: f32,
    pub h: f32,
    pub below: f32,
}

/// One glyph file of the alphabet.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureGlyph {
    /// File stem (without `.svg`).
    pub stem: String,
    pub ch: char,
    pub spec: Spec,
}

const fn s(kind: Kind, w: f32, h: f32, below: f32) -> Spec {
    Spec { kind, w, h, below }
}

/// Design table for the supported characters.
pub fn spec_for(c: char) -> Option<Spec> {
    use Kind::*;
    Some(match c {
        // flat capitals
        'E' | 'F' | 'H' | 'L' | 'T' | 'Z' => s(Rect, 40.0, CAP, 0.0),
        'I' => s(Rect, 12.0, CAP, 0.0),
        'M' | 'W' => s(Rect, 56.0, CAP, 0.0),
        'A' | 'V' | 'Y' => s(Triangle, 44.0, CAP, 0.0),
        'B' | 'D' | 'K' | 'N' | 'P' | 'R' | 'X' => s(Rect, 40.0, CAP, 0.0),
        // round capitals (overshoot)
        'O' => s(Ring, 46.0, CAP + 2.0, 1.0),
        'C' | 'G' | 'S' | 'Q' => s(Ellipse, 44.0, CAP + 2.0, 1.0),
        'U' | 'J' => s(Rect, 40.0, CAP + 2.0, 1.0),
        // digits
        '0' => s(Ring, 36.0, CAP + 2.0, 1.0),
        '3' | '6' | '8' | '9' => s(Ellipse, 36.0, CAP + 2.0, 1.0),
        '1' | '2' | '4' | '5' | '7' => s(Rect, 34.0, CAP, 0.0),
        // flat x-height lowercase
        'x' | 'z' | 'v' | 'w' | 'u' | 'n' | 'r' => s(Rect, 34.0, XH, 0.0),
        'm' => s(Rect, 56.0, XH, 0.0),
        // round lowercase
        'o' => s(Ring, 36.0, XH + 2.0, 1.0),
        'c' | 'e' | 's' | 'a' => s(Ellipse, 34.0, XH + 2.0, 1.0),
        // ascenders
        'b' | 'd' | 'f' | 'h' | 'k' | 'l' => s(Rect, 34.0, 64.0, 0.0),
        't' => s(Rect, 20.0, 54.0, 0.0),
        'i' => s(Rect, 12.0, 56.0, 0.0),
        // descenders: top aligned to the x-height
        'g' | 'p' | 'q' | 'y' => s(Rect, 34.0, XH + DESC, DESC),
        'j' => s(Rect, 12.0, 56.0 + DESC, DESC),
        // punctuation
        '.' => s(Rect, 10.0, 10.0, 0.0),
        ',' => s(Rect, 10.0, 18.0, 8.0),
        '-' => s(Rect, 28.0, 8.0, -19.0),
        '+' => s(Plus, 28.0, 28.0, -16.0),
        '\u{20ac}' => s(Ellipse, 40.0, CAP, 0.0),
        '\u{e9}' => s(Ellipse, 34.0, XH + 14.0, 0.0),
        _ => return None,
    })
}

fn ellipse_path(w: f32, h: f32, inset: f32) -> String {
    let (rx, ry) = (w / 2.0 - inset, h / 2.0 - inset);
    let (cx, cy) = (w / 2.0, h / 2.0);
    format!("M{x0} {cy}A{rx} {ry} 0 1 1 {x1} {cy}A{rx} {ry} 0 1 1 {x0} {cy}Z", x0 = cx - rx, x1 = cx + rx)
}

/// SVG element(s) for a shape whose top-left ink corner is at (0, 0). `level` is the drawn weight: -1 (light) .. 0 (regular) .. +1 (bold) and
/// changes only coordinates, never the contour or segment structure, so the drawings of one glyph
/// at different levels are compatible masters.
fn shape_markup_at(sp: Spec, level: f32) -> String {
    match sp.kind {
        Kind::Rect => format!("<path d=\"M0 0H{w}V{h}H0Z\"/>", w = sp.w, h = sp.h),
        Kind::Ellipse => format!("<path d=\"{}\"/>", ellipse_path(sp.w, sp.h, 0.0)),
        Kind::Ring => format!(
            "<path fill-rule=\"evenodd\" d=\"{}{}\"/>",
            ellipse_path(sp.w, sp.h, 0.0),
            ellipse_path(sp.w, sp.h, sp.w.min(sp.h) * (0.22 + 0.08 * level))
        ),
        Kind::Triangle => {
            format!("<path d=\"M0 {h}L{m} 0L{w} {h}Z\"/>", w = sp.w, h = sp.h, m = sp.w / 2.0)
        }
        // 28x28 ink: stroke width 8, butt caps, arms of length 28 and 28 crossing in the middle.
        Kind::Plus => format!(
            "<path fill=\"none\" stroke=\"#000\" stroke-width=\"{}\" stroke-linecap=\"butt\" d=\"M0 14H28M14 0V28\"/>",
            8.0 + 4.0 * level
        ),
    }
}

/// Complete SVG document for a glyph in the given layout. `px_attrs` adds `width`/`height`
/// attributes in a different unit scale than the viewBox (which a correct importer ignores).
pub fn svg_for(sp: Spec, layout: Layout, px_attrs: bool) -> String {
    svg_for_weight(sp, layout, px_attrs, 0.0)
}

/// [`svg_for`] drawn at weight `level` (-1 light .. 0 regular .. +1 bold): stems and counters change,
/// the height (and so the scale and the baseline) does not.
pub fn svg_for_weight(sp: Spec, layout: Layout, px_attrs: bool, level: f32) -> String {
    let sp = Spec { w: sp.w + 6.0 * level * if matches!(sp.kind, Kind::Plus) { 0.0 } else { 1.0 }, ..sp };
    let body = shape_markup_at(sp, level);
    match layout {
        Layout::Tight => {
            let size = if px_attrs {
                format!(" width=\"{}px\" height=\"{}px\"", sp.w * 4.0, sp.h * 4.0)
            } else {
                String::new()
            };
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"{size}><g fill=\"#000\">{body}</g></svg>\n",
                w = sp.w,
                h = sp.h
            )
        }
        Layout::Frame => {
            let x = (100.0 - sp.w) / 2.0;
            let y = FRAME_BASELINE_Y + sp.below - sp.h;
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><g fill=\"#000\" transform=\"translate({x} {y})\">{body}</g></svg>\n"
            )
        }
    }
}

/// File stem used for a character in the standard alphabet. Deliberately mixes naming styles so
/// that one build exercises most of docs/GLYPH-NAMING.md while staying safe on case-insensitive
/// disks.
pub fn stem_for(c: char) -> String {
    match c {
        'K' => "upper_k".into(),
        'Q' => "capital-Q".into(),
        'Y' => "0x59".into(),
        'X' => "u0058".into(),
        'Z' => "uni005A".into(),
        'A'..='Z' => format!("U+{:04X}", c as u32),
        'a'..='z' | '0'..='9' => c.to_string(),
        '.' => "period".into(),
        ',' => "comma".into(),
        '-' => "hyphen".into(),
        '+' => "U+002B".into(),
        '\u{20ac}' => "\u{20ac}".into(),
        // NFD on disk (e + combining acute) to exercise NFC normalisation of file names.
        '\u{e9}' => "e\u{301}".into(),
        _ => format!("U+{:04X}", c as u32),
    }
}

/// Characters of the full synthetic alphabet.
pub fn alphabet_chars() -> Vec<char> {
    let mut v: Vec<char> = ('A'..='Z').chain('a'..='z').chain('0'..='9').collect();
    v.extend(['.', ',', '-', '+', '\u{20ac}', '\u{e9}']);
    v
}

/// Names of the extra (non-alphabet) files written by [`write_extras`].
pub const LIGATURE_STEM: &str = "f_i";
pub const ALTERNATE_STEM: &str = "a.alt";
pub const UNMAPPABLE_STEM: &str = "logo";
pub const SS01_STEM: &str = "g.ss01";

/// Write `chars` into `dir`. Returns the written glyphs.
pub fn write_chars(dir: &Path, chars: &[char], layout: Layout) -> Vec<FixtureGlyph> {
    fs::create_dir_all(dir).expect("create fixture dir");
    chars
        .iter()
        .enumerate()
        .map(|(i, &ch)| {
            let spec = spec_for(ch).unwrap_or_else(|| panic!("no spec for {ch:?}"));
            let stem = stem_for(ch);
            fs::write(dir.join(format!("{stem}.svg")), svg_for(spec, layout, i % 3 == 0)).expect("write svg");
            FixtureGlyph { stem, ch, spec }
        })
        .collect()
}

/// Write the full synthetic alphabet.
pub fn write_alphabet(dir: &Path, layout: Layout) -> Vec<FixtureGlyph> {
    write_chars(dir, &alphabet_chars(), layout)
}

/// Ligature `f_i`, alternates `a.alt` / `g.ss01` and the unmappable `logo` file.
pub fn write_extras(dir: &Path, layout: Layout) {
    let lig = Spec { kind: Kind::Rect, w: 52.0, h: 64.0, below: 0.0 };
    let alt = Spec { kind: Kind::Ellipse, w: 34.0, h: XH + 2.0, below: 1.0 };
    let logo = Spec { kind: Kind::Triangle, w: 60.0, h: 60.0, below: 0.0 };
    let ss01 = Spec { kind: Kind::Ellipse, w: 34.0, h: XH + DESC, below: DESC };
    for (stem, sp) in [(LIGATURE_STEM, lig), (ALTERNATE_STEM, alt), (UNMAPPABLE_STEM, logo), (SS01_STEM, ss01)] {
        fs::write(dir.join(format!("{stem}.svg")), svg_for(sp, layout, false)).expect("write extra svg");
    }
}

/// Characters of the small multi-weight fixture families.
pub fn weight_chars() -> Vec<char> {
    "HEOIMxzonlhgpf1.-+".chars().collect()
}

/// Write `chars` (and the ligature `f_i`) drawn at weight `level` (-1 light .. +1 bold) into `dir`,
/// framed on the shared artboard so every weight shares one baseline. The folder of one weight and
/// the folder of another have the same file names and compatible contours.
pub fn write_weight_set(dir: &Path, chars: &[char], level: f32) {
    fs::create_dir_all(dir).expect("create fixture dir");
    for &ch in chars {
        let spec = spec_for(ch).unwrap_or_else(|| panic!("no spec for {ch:?}"));
        fs::write(dir.join(format!("{}.svg", stem_for(ch))), svg_for_weight(spec, Layout::Frame, false, level))
            .expect("write svg");
    }
    let lig = Spec { kind: Kind::Rect, w: 52.0, h: 64.0, below: 0.0 };
    fs::write(dir.join(format!("{LIGATURE_STEM}.svg")), svg_for_weight(lig, Layout::Frame, false, level))
        .expect("write ligature");
}

/// Characters of the committed `tests/fixtures/mini` set (<= 40 files in total with extras).
pub fn mini_chars() -> Vec<char> {
    "HELOIMxzonlhkgpqyfi123.,-+".chars().collect()
}

/// A reasonable `myfonty.toml` for the committed mini fixture.
pub const MINI_CONFIG: &str = r#"# Test fixture configuration (see docs/CONFIG.md).
[input]
dir = "."

[names]
family = "Mini Fixture"
version = "1.000"
license = "CC0-1.0"

[output]
dir = "dist"
formats = ["ttf", "otf", "woff", "woff2", "eot", "svg"]
timestamp = 1700000000
"#;
