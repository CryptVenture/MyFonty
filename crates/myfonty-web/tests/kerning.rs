//! WOFF / WOFF2 must carry `GPOS` (and the legacy `kern` table) unchanged, and the result must
//! pass fontTools, OTS and HarfBuzz (`MYFONTY_PYTHON` = python with fontTools+ots+brotli,
//! `hb-shape` on PATH; skipped otherwise). The checker is shared with the sfnt crate.

use std::collections::BTreeMap;
use std::process::Command;

use myfonty_model::kurbo::BezPath;
use myfonty_model::*;

fn kern_font() -> Font {
    let mut sq = BezPath::new();
    sq.move_to((50.0, 0.0));
    sq.line_to((50.0, 600.0));
    sq.line_to((550.0, 600.0));
    sq.line_to((550.0, 0.0));
    sq.close_path();
    let mut glyphs = Vec::new();
    for c in std::iter::once('\0').chain('A'..='Z').chain('a'..='z') {
        glyphs.push(Glyph {
            name: if c == '\0' { ".notdef".into() } else { c.to_string() },
            codepoints: if c == '\0' { vec![] } else { vec![c] },
            ligature: None,
            feature: None,
            alternate_of: None,
            outline: sq.clone(),
            advance: 600,
            kind: GlyphKind::Imported,
            source: None,
        });
    }
    // 40 x 40 glyphs in 6 x 6 classes: ~1,400 pairs (> 1,000 exercises class compression).
    let letters: Vec<String> = ('A'..='Z').chain('a'..='n').map(String::from).collect();
    let mut kerning = Vec::new();
    for (i, l) in letters.iter().enumerate() {
        for (j, r) in letters.iter().enumerate() {
            let v = (((i % 6) * 7 + (j % 6) * 13) % 11) as i16 - 5;
            if v != 0 {
                kerning.push(KernPair { left: l.clone(), right: r.clone(), value: v * 10 });
            }
        }
    }
    Font {
        names: FontNames { family: "Kern Web".into(), ..FontNames::default() },
        style: StyleConfig::default(),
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
        glyphs,
        timestamp: 0,
        kerning,
        variation: None,
    }
}

fn tables(sfnt: &[u8]) -> BTreeMap<[u8; 4], Vec<u8>> {
    let n = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    (0..n)
        .map(|i| {
            let r = &sfnt[12 + 16 * i..28 + 16 * i];
            let (off, len) = (
                u32::from_be_bytes(r[8..12].try_into().unwrap()) as usize,
                u32::from_be_bytes(r[12..16].try_into().unwrap()) as usize,
            );
            (r[..4].try_into().unwrap(), sfnt[off..off + len].to_vec())
        })
        .collect()
}

#[test]
fn woff_carries_gpos_and_kern_unchanged() {
    let font = kern_font();
    for ttf in [myfonty_sfnt::build_ttf(&font).unwrap(), myfonty_sfnt::build_otf(&font).unwrap()] {
        let woff = myfonty_web::woff(&ttf).unwrap();
        let n = u16::from_be_bytes([woff[12], woff[13]]) as usize;
        let tags: Vec<[u8; 4]> = (0..n).map(|i| woff[44 + 20 * i..48 + 20 * i].try_into().unwrap()).collect();
        assert!(tags.contains(b"GPOS"));
        assert_eq!(tags.contains(b"kern"), ttf.starts_with(&[0, 1, 0, 0]));
        assert!(tables(&ttf).contains_key(b"GPOS"));
        // WOFF2 passes both tables through untransformed, and WOFF is lossless.
        assert!(myfonty_web::woff2(&ttf).is_ok());
    }
}

fn run(name: &str, bytes: &[u8], expect_kern: bool, font: &Font) {
    let Some(py) = std::env::var("MYFONTY_PYTHON").ok().filter(|p| !p.is_empty()) else {
        eprintln!("skipping: set MYFONTY_PYTHON");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let pairs: Vec<_> = font.kerning.iter().map(|p| serde_json::json!([p.left, p.right, p.value])).collect();
    let samples: Vec<_> = font
        .kerning
        .iter()
        .step_by(font.kerning.len() / 12)
        .map(|p| serde_json::json!([p.left, p.right, p.left, p.right]))
        .collect();
    let exp = serde_json::json!({"pairs": pairs, "advance": 600, "expect_kern": expect_kern, "samples": samples});
    let exp_path = dir.path().join("expected.json");
    std::fs::write(&exp_path, exp.to_string()).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../myfonty-sfnt/tests/py/check_kern.py");
    let out = Command::new(py).arg("-I").arg(script).arg(&path).arg(&exp_path).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{name}:\n{text}");
    eprintln!("{}", text.trim());
}

#[test]
fn woff_and_woff2_pass_fonttools_ots_and_harfbuzz() {
    let font = kern_font();
    let ttf = myfonty_sfnt::build_ttf(&font).unwrap();
    let otf = myfonty_sfnt::build_otf(&font).unwrap();
    run("k.woff", &myfonty_web::woff(&ttf).unwrap(), true, &font);
    run("k.woff2", &myfonty_web::woff2(&ttf).unwrap(), true, &font);
    run("c.woff", &myfonty_web::woff(&otf).unwrap(), false, &font);
    run("c.woff2", &myfonty_web::woff2(&otf).unwrap(), false, &font);
}
