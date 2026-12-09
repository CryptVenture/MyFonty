//! Synthetic SVG fonts of very different kinds, used to prove that automatic weights cope with
//! "absolutely any font": high-contrast serif, monoline script with overlapping strokes, stencil,
//! icon font without letters, a Cyrillic/Greek-only set, a digits-only set, plus a heavy and a
//! light geometric sans for weight detection.
//!
//! Every glyph is drawn on a shared 100x100 artboard (baseline y = 80, cap height 60, x-height 42,
//! ascender 64), so the folders import in frame mode. Everything is generated from code: no
//! third-party artwork.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

const BASE: f32 = 80.0;
const CAP: f32 = 60.0;
const XH: f32 = 42.0;
const ASC: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontType {
    /// Thick stems, hairline bars and serifs.
    Didone,
    /// Round-capped monoline strokes whose pieces overlap.
    Script,
    /// Glyphs cut into separate pieces by gaps.
    Stencil,
    /// Dingbats and symbols, no letters at all.
    Icons,
    /// Cyrillic and Greek capitals only, no Latin.
    CyrGreek,
    /// The ten digits only, drawn with strokes.
    Digits,
    /// Heavy geometric sans (stem 18.7% of the cap height).
    Heavy,
    /// Light geometric sans (stem 5% of the cap height).
    Light,
}

impl FontType {
    pub const ALL: [FontType; 8] = [
        FontType::Didone,
        FontType::Script,
        FontType::Stencil,
        FontType::Icons,
        FontType::CyrGreek,
        FontType::Digits,
        FontType::Heavy,
        FontType::Light,
    ];
    pub fn name(self) -> &'static str {
        match self {
            FontType::Didone => "didone",
            FontType::Script => "script",
            FontType::Stencil => "stencil",
            FontType::Icons => "icons",
            FontType::CyrGreek => "cyrgreek",
            FontType::Digits => "digits",
            FontType::Heavy => "heavy",
            FontType::Light => "light",
        }
    }
}

/// Path builder in artboard coordinates.
#[derive(Default)]
struct P(String);

impl P {
    fn poly(&mut self, pts: &[(f32, f32)]) -> &mut Self {
        for (i, (x, y)) in pts.iter().enumerate() {
            let _ = write!(self.0, "{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" });
        }
        self.0.push('Z');
        self
    }
    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> &mut Self {
        self.poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
    }
    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) -> &mut Self {
        let _ = write!(
            self.0,
            "M{:.2} {cy:.2}A{rx:.2} {ry:.2} 0 1 1 {:.2} {cy:.2}A{rx:.2} {ry:.2} 0 1 1 {:.2} {cy:.2}Z",
            cx - rx,
            cx + rx,
            cx - rx
        );
        self
    }
    /// Ring: outer ellipse of the box, inner one inset by `sx` / `sy`.
    fn ring(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, sx: f32, sy: f32) -> &mut Self {
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        self.ellipse(cx, cy, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
        self.ellipse(cx, cy, (x1 - x0) / 2.0 - sx, (y1 - y0) / 2.0 - sy)
    }
    fn raw(&mut self, d: &str) -> &mut Self {
        self.0.push_str(d);
        self
    }
}

const FILL: &str = "<g fill=\"#000\" fill-rule=\"evenodd\">";

fn svg_fill(d: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">{FILL}<path d=\"{d}\"/></g></svg>\n")
}

/// Non-zero fill for outlines that rely on overlapping contours.
fn svg_nonzero(d: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><path fill=\"#000\" d=\"{d}\"/></svg>\n")
}

fn svg_stroke(d: &str, w: f32, round: bool) -> String {
    let (cap, join) = if round { ("round", "round") } else { ("butt", "miter") };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><path fill=\"none\" stroke=\"#000\" stroke-width=\"{w}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" d=\"{d}\"/></svg>\n"
    )
}

fn file(dir: &Path, stem: &str, svg: String) {
    fs::write(dir.join(format!("{stem}.svg")), svg).expect("write fixture svg");
}

fn cp(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

// ---- letter skeletons shared by the sans, serif and stencil designs --------------------------------------

struct Ink {
    /// vertical stem
    s: f32,
    /// horizontal bar / hairline
    b: f32,
    /// serif half-length beyond the stem and its thickness (0 = sans)
    sx: f32,
    sh: f32,
    /// vertical stem contrast of round glyphs (inner inset in y)
    ry: f32,
}

/// A vertical stem x..x+s from `top` to the baseline, with serifs when the design has them.
fn stem(p: &mut P, x: f32, top: f32, k: &Ink, top_serif: bool, foot_serif: bool) {
    let s = k.s;
    let mut pts = Vec::new();
    if k.sh > 0.0 && top_serif {
        pts.extend([(x - k.sx, top), (x + s + k.sx, top), (x + s + k.sx, top + k.sh), (x + s, top + k.sh)]);
    } else {
        pts.extend([(x, top), (x + s, top)]);
    }
    if k.sh > 0.0 && foot_serif {
        pts.extend([(x + s, BASE - k.sh), (x + s + k.sx, BASE - k.sh), (x + s + k.sx, BASE), (x - k.sx, BASE)]);
        pts.extend([(x - k.sx, BASE - k.sh), (x, BASE - k.sh)]);
    } else {
        pts.extend([(x + s, BASE), (x, BASE)]);
    }
    if k.sh > 0.0 && top_serif {
        pts.push((x, top + k.sh));
    }
    p.poly(&pts);
}

/// Capital/lowercase letter by role; `x` is the left edge of the ink, `w` its width. Pieces overlap
/// where a real font would also overlap them (H bar over the stems) only when `overlap` is set.
fn letter(p: &mut P, ch: char, x: f32, w: f32, k: &Ink, overlap: bool) {
    let top = BASE - CAP;
    let (s, b) = (k.s, k.b);
    let mid = BASE - CAP / 2.0;
    match ch {
        'I' => stem(p, x, top, k, true, true),
        'l' => stem(p, x, BASE - ASC, k, true, true),
        'i' => {
            stem(p, x, BASE - XH, k, true, true);
            p.rect(x, BASE - XH - 3.0 * s - 2.0, x + s, BASE - XH - 2.0);
        }
        'H' if overlap => {
            stem(p, x, top, k, true, true);
            stem(p, x + w - s, top, k, true, true);
            p.rect(x + s * 0.5, mid - b / 2.0, x + w - s * 0.5, mid + b / 2.0);
        }
        'H' => {
            let (xr, h) = (x + w, b / 2.0);
            if k.sh > 0.0 {
                p.poly(&[
                    (x - k.sx, top),
                    (x + s + k.sx, top),
                    (x + s + k.sx, top + k.sh),
                    (x + s, top + k.sh),
                    (x + s, mid - h),
                    (xr - s, mid - h),
                    (xr - s, top + k.sh),
                    (xr - s - k.sx, top + k.sh),
                    (xr - s - k.sx, top),
                    (xr + k.sx, top),
                    (xr + k.sx, top + k.sh),
                    (xr, top + k.sh),
                    (xr, BASE - k.sh),
                    (xr + k.sx, BASE - k.sh),
                    (xr + k.sx, BASE),
                    (xr - s - k.sx, BASE),
                    (xr - s - k.sx, BASE - k.sh),
                    (xr - s, BASE - k.sh),
                    (xr - s, mid + h),
                    (x + s, mid + h),
                    (x + s, BASE - k.sh),
                    (x + s + k.sx, BASE - k.sh),
                    (x + s + k.sx, BASE),
                    (x - k.sx, BASE),
                    (x - k.sx, BASE - k.sh),
                    (x, BASE - k.sh),
                    (x, top + k.sh),
                    (x - k.sx, top + k.sh),
                ]);
            } else {
                p.poly(&[
                    (x, top),
                    (x + s, top),
                    (x + s, mid - h),
                    (xr - s, mid - h),
                    (xr - s, top),
                    (xr, top),
                    (xr, BASE),
                    (xr - s, BASE),
                    (xr - s, mid + h),
                    (x + s, mid + h),
                    (x + s, BASE),
                    (x, BASE),
                ]);
            }
        }
        'E' => {
            let xr = x + w;
            p.poly(&[
                (x, top),
                (xr, top),
                (xr, top + b),
                (x + s, top + b),
                (x + s, mid - b / 2.0),
                (xr - 4.0, mid - b / 2.0),
                (xr - 4.0, mid + b / 2.0),
                (x + s, mid + b / 2.0),
                (x + s, BASE - b),
                (xr, BASE - b),
                (xr, BASE),
                (x, BASE),
            ]);
        }
        'L' => {
            p.poly(&[(x, top), (x + s, top), (x + s, BASE - b), (x + w, BASE - b), (x + w, BASE), (x, BASE)]);
        }
        'T' => {
            let xm = x + (w - s) / 2.0;
            p.poly(&[
                (x, top),
                (x + w, top),
                (x + w, top + b),
                (xm + s, top + b),
                (xm + s, BASE),
                (xm, BASE),
                (xm, top + b),
                (x, top + b),
            ]);
        }
        // n / Cyrillic-Greek Pi shape: two legs under a top bar
        'n' | 'P' => {
            let t = if ch == 'n' { BASE - XH } else { top };
            let xr = x + w;
            p.poly(&[
                (x, t),
                (xr, t),
                (xr, BASE),
                (xr - s, BASE),
                (xr - s, t + b),
                (x + s, t + b),
                (x + s, BASE),
                (x, BASE),
            ]);
        }
        'u' => {
            let t = BASE - XH;
            let xr = x + w;
            p.poly(&[
                (x, t),
                (x + s, t),
                (x + s, BASE - b),
                (xr - s, BASE - b),
                (xr - s, t),
                (xr, t),
                (xr, BASE),
                (x, BASE),
            ]);
        }
        'o' => {
            p.ring(x, BASE - XH - 1.0, x + w, BASE + 1.0, s * 0.95, k.ry);
        }
        'O' => {
            p.ring(x, top - 1.0, x + w, BASE + 1.0, s, k.ry);
        }
        _ => {}
    }
}

fn latin_widths(ch: char) -> f32 {
    match ch {
        'I' | 'l' | 'i' => 0.0,
        'H' | 'n' | 'u' | 'P' => 34.0,
        'E' | 'L' => 28.0,
        'T' => 32.0,
        'o' => 34.0,
        'O' => 44.0,
        _ => 30.0,
    }
}

fn write_letters(dir: &Path, chars: &[(char, char, &str)], k: &Ink, overlap: bool) {
    for (drawn, code, name) in chars {
        let mut p = P::default();
        let narrow = matches!(drawn, 'I' | 'l' | 'i');
        let w = if narrow { k.s + 2.0 * k.sx } else { latin_widths(*drawn) };
        let x = 50.0 - w / 2.0 + if narrow { k.sx } else { 0.0 };
        letter(&mut p, *drawn, x, if narrow { k.s } else { w }, k, overlap);
        let stem_name = if name.is_empty() { cp(*code) } else { (*name).to_string() };
        file(dir, &stem_name, svg_fill(&p.0));
    }
}

fn latin_set() -> Vec<(char, char, &'static str)> {
    "HIELTlinuoO".chars().map(|c| (c, c, "")).collect()
}

/// A "1" with flag drawn as one polygon.
fn one(p: &mut P, x: f32, k: &Ink) {
    let (s, top) = (k.s, BASE - CAP);
    p.poly(&[
        (x - 8.0, top + 9.0),
        (x + s, top),
        (x + s, BASE),
        (x, BASE),
        (x, top + k.s * 0.8 + 5.0),
        (x - 8.0, top + 9.0 + k.s * 0.8),
    ]);
}

// ---- the fixtures --------------------------------------------------------------------------------------------

/// Write the fixture `ty` into `dir` (created if missing). Returns the character count.
pub fn write(dir: &Path, ty: FontType) -> usize {
    fs::create_dir_all(dir).expect("create fixture dir");
    match ty {
        FontType::Didone => {
            let k = Ink { s: 7.5, b: 1.5, sx: 4.5, sh: 1.3, ry: 1.2 };
            write_letters(dir, &latin_set(), &k, true);
            let mut p = P::default();
            one(&mut p, 52.0, &k);
            file(dir, "one", svg_fill(&p.0));
            12
        }
        FontType::Heavy | FontType::Light => {
            let s = if ty == FontType::Heavy { 0.187 * CAP } else { 0.05 * CAP };
            let k = Ink { s, b: s * 0.9, sx: 0.0, sh: 0.0, ry: s };
            write_letters(dir, &latin_set(), &k, false);
            let mut p = P::default();
            one(&mut p, 52.0, &k);
            file(dir, "one", svg_fill(&p.0));
            12
        }
        FontType::Stencil => {
            // glyphs cut by gaps of 2.4 units
            let (s, g) = (8.0f32, 2.4f32);
            let top = BASE - CAP;
            let mid = BASE - CAP / 2.0;
            let mut h = P::default();
            let (x, w) = (33.0, 34.0);
            h.rect(x, top, x + s, mid - g / 2.0).rect(x, mid + g / 2.0, x + s, BASE);
            h.rect(x + w - s, top, x + w, mid - g / 2.0).rect(x + w - s, mid + g / 2.0, x + w, BASE);
            h.rect(x + s + g, mid - 3.0, x + w - s - g, mid + 3.0);
            file(dir, &cp('H'), svg_fill(&h.0));
            let mut i = P::default();
            i.rect(46.0, top, 54.0, mid - g / 2.0).rect(46.0, mid + g / 2.0, 54.0, BASE);
            file(dir, &cp('I'), svg_fill(&i.0));
            let mut l = P::default();
            l.rect(36.0, top, 44.0, BASE - 8.0 - g).rect(36.0, BASE - 8.0, 64.0, BASE);
            file(dir, &cp('L'), svg_fill(&l.0));
            let mut t = P::default();
            t.rect(34.0, top, 66.0, top + 7.0).rect(46.0, top + 7.0 + g, 54.0, BASE);
            file(dir, &cp('T'), svg_fill(&t.0));
            let mut e = P::default();
            e.rect(36.0, top, 44.0, BASE).rect(44.0 + g, top, 64.0, top + 7.0).rect(
                44.0 + g,
                mid - 3.5,
                60.0,
                mid + 3.5,
            );
            e.rect(44.0 + g, BASE - 7.0, 64.0, BASE);
            file(dir, &cp('E'), svg_fill(&e.0));
            // O: two C-shaped halves split at the top and the bottom
            let mut o = P::default();
            let (cx, cy, rx, ry) = (50.0, mid, 22.0f32, 31.0f32);
            let (ix, iy) = (rx - s, ry - s);
            let half = |sign: f32| {
                let gx = g / 2.0;
                let ox = (rx * rx - (rx * gx / ry).powi(2)).sqrt().max(0.0);
                let _ = ox;
                format!(
                    "M{x0:.2} {y0:.2}A{rx} {ry} 0 0 {sw} {x0:.2} {y1:.2}L{x2:.2} {y1:.2}A{ix} {iy} 0 0 {sw2} {x2:.2} {y0:.2}Z",
                    x0 = cx + sign * gx,
                    y0 = cy - ry * (1.0 - (gx / rx).powi(2)).sqrt(),
                    y1 = cy + ry * (1.0 - (gx / rx).powi(2)).sqrt(),
                    x2 = cx + sign * gx,
                    sw = if sign > 0.0 { 1 } else { 0 },
                    sw2 = if sign > 0.0 { 0 } else { 1 },
                )
            };
            o.raw(&half(1.0)).raw(&half(-1.0));
            file(dir, &cp('O'), svg_fill(&o.0));
            let mut n = P::default();
            n.rect(34.0, BASE - XH, 34.0 + s, BASE).rect(34.0 + s + g, BASE - XH, 66.0, BASE - XH + 7.0).rect(
                66.0 - s,
                BASE - XH + 7.0 + g,
                66.0,
                BASE,
            );
            file(dir, &cp('n'), svg_fill(&n.0));
            let mut l2 = P::default();
            l2.rect(46.0, BASE - ASC, 54.0, mid).rect(46.0, mid + g, 54.0, BASE);
            file(dir, &cp('l'), svg_fill(&l2.0));
            let (_, _) = (ix, iy);
            8
        }
        FontType::Script => {
            let w = 5.5;
            let strokes: &[(&str, &str)] = &[
                ("I", "M50 22L50 78"),
                ("l", "M44 78C40 50 46 18 54 18C60 18 56 50 52 78"),
                ("i", "M50 42L50 78"),
                ("H", "M36 22L36 78M64 22L64 78M36 50L64 50"),
                ("E", "M64 24C50 18 38 26 38 38C38 50 54 46 40 52C34 62 42 78 66 76"),
                ("L", "M42 22L42 76C50 80 58 80 66 76"),
                ("T", "M34 24L66 24M50 24L50 78"),
                ("n", "M38 78L38 42M38 52C40 40 62 38 62 54L62 78"),
                ("u", "M38 42L38 66C38 82 62 82 62 66M62 42L62 78"),
                ("o", "M50 42C34 42 34 78 50 78C66 78 66 42 50 42Z"),
                ("O", "M50 20C28 20 28 80 50 80C72 80 72 20 50 20Z"),
            ];
            for (c, d) in strokes {
                file(dir, &cp(c.chars().next().unwrap()), svg_stroke(d, w, true));
            }
            let _ = svg_nonzero;
            11
        }
        FontType::Icons => {
            let mut n = 0;
            let mut add = |c: char, d: String| {
                file(dir, &cp(c), svg_fill(&d));
                n += 1;
            };
            // star
            let mut st = P::default();
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32) / 5.0 - std::f32::consts::FRAC_PI_2;
                    let r = if i % 2 == 0 { 32.0 } else { 13.0 };
                    (50.0 + r * a.cos(), 50.0 + r * a.sin())
                })
                .collect();
            st.poly(&pts);
            add('\u{2605}', st.0);
            add('\u{25cf}', {
                let mut p = P::default();
                p.ring(20.0, 20.0, 80.0, 80.0, 18.0, 18.0);
                p.0
            });
            add('\u{25a0}', {
                let mut p = P::default();
                p.rect(22.0, 22.0, 78.0, 78.0).rect(40.0, 40.0, 60.0, 60.0);
                p.0
            });
            add('\u{25b2}', {
                let mut p = P::default();
                p.poly(&[(50.0, 20.0), (82.0, 76.0), (18.0, 76.0)]);
                p.0
            });
            add('\u{25c6}', {
                let mut p = P::default();
                p.poly(&[(50.0, 16.0), (80.0, 50.0), (50.0, 84.0), (20.0, 50.0)]);
                p.0
            });
            add('\u{271a}', {
                let mut p = P::default();
                p.poly(&[
                    (40.0, 20.0),
                    (60.0, 20.0),
                    (60.0, 40.0),
                    (80.0, 40.0),
                    (80.0, 60.0),
                    (60.0, 60.0),
                    (60.0, 80.0),
                    (40.0, 80.0),
                    (40.0, 60.0),
                    (20.0, 60.0),
                    (20.0, 40.0),
                    (40.0, 40.0),
                ]);
                p.0
            });
            add('\u{2192}', {
                let mut p = P::default();
                p.poly(&[
                    (16.0, 44.0),
                    (58.0, 44.0),
                    (58.0, 26.0),
                    (86.0, 50.0),
                    (58.0, 74.0),
                    (58.0, 56.0),
                    (16.0, 56.0),
                ]);
                p.0
            });
            add('\u{2665}', "M50 82C10 52 18 22 36 22C44 22 50 28 50 34C50 28 56 22 64 22C82 22 90 52 50 82Z".into());
            add('\u{2713}', {
                let mut p = P::default();
                p.poly(&[(18.0, 54.0), (28.0, 44.0), (42.0, 58.0), (72.0, 22.0), (82.0, 32.0), (42.0, 78.0)]);
                p.0
            });
            n
        }
        FontType::CyrGreek => {
            let k = Ink { s: 8.0, b: 7.0, sx: 0.0, sh: 0.0, ry: 8.0 };
            let set: Vec<(char, char, &str)> = vec![
                ('H', '\u{41d}', ""),
                ('E', '\u{415}', ""),
                ('T', '\u{422}', ""),
                ('P', '\u{41f}', ""),
                ('O', '\u{41e}', ""),
                ('H', '\u{397}', ""),
                ('E', '\u{395}', ""),
                ('T', '\u{3a4}', ""),
                ('P', '\u{3a0}', ""),
                ('O', '\u{39f}', ""),
                ('I', '\u{399}', ""),
                ('o', '\u{3bf}', ""),
            ];
            write_letters(dir, &set, &k, false);
            set.len()
        }
        FontType::Digits => {
            let w = 6.5;
            let strokes: &[(&str, &str)] = &[
                ("0", "M50 20C30 20 30 80 50 80C70 80 70 20 50 20Z"),
                ("1", "M40 32L52 20L52 80"),
                ("2", "M32 34C32 14 68 14 68 34C68 50 36 62 32 80L70 80"),
                ("3", "M32 26C42 14 68 18 66 34C65 46 52 48 50 48C64 48 70 58 66 68C62 82 38 84 30 70"),
                ("4", "M60 80L60 20L28 62L72 62"),
                ("5", "M66 20L36 20L34 48C50 40 70 48 68 64C66 82 40 84 30 72"),
                ("6", "M64 24C40 14 30 40 32 62C34 86 68 84 68 64C68 46 40 44 32 62"),
                ("7", "M30 20L70 20L44 80"),
                ("8", "M50 20C32 20 32 48 50 48C68 48 68 20 50 20ZM50 48C28 48 28 80 50 80C72 80 72 48 50 48Z"),
                ("9", "M36 76C60 86 70 60 68 38C66 14 32 16 32 36C32 54 60 56 68 38"),
            ];
            for (c, d) in strokes {
                file(dir, &cp(c.chars().next().unwrap()), svg_stroke(d, w, false));
            }
            10
        }
    }
}
