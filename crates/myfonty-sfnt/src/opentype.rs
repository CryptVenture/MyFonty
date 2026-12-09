//! OpenType/CFF (`OTTO`) font assembly.
//!
//! Shared tables (`head hhea hmtx cmap name OS/2 post` and `GSUB` when needed) come from
//! [`crate::common`]; this module only adds `maxp` 0.5 and the `CFF ` table from
//! [`crate::cff`]. `post` is format 3 for CFF flavour: glyph names live in the CFF charset.

use myfonty_model::{Error, Font, Result};

use crate::cff::encode_cff;
use crate::common::{Flavor, assemble, maxp_cff};

/// OpenType/CFF font bytes for `font`.
pub fn build_otf(font: &Font) -> Result<Vec<u8>> {
    build_otf_with_win_extent(font, None)
}

/// Like [`build_otf`] with the family-wide `usWinAscent` / `usWinDescent` extent (see
/// [`crate::family_win_extent`]).
pub fn build_otf_with_win_extent(font: &Font, win_extent: Option<(i32, i32)>) -> Result<Vec<u8>> {
    let num_glyphs = u16::try_from(font.glyphs.len())
        .map_err(|_| Error::Build(format!("font has {} glyphs; the limit is 65535", font.glyphs.len())))?;
    let bounds = crate::common::outline_bounds(font)?;
    let extras = crate::common::Extras { win_extent, ..Default::default() };
    let mut tables = crate::common::common_tables_extra(font, Flavor::Cff, &bounds, &extras)?;
    tables.push(maxp_cff(num_glyphs));
    tables.push((*b"CFF ", encode_cff(font)?));
    Ok(assemble(tables, Flavor::Cff))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use read_fonts::TableProvider;
    use skrifa::string::StringId;
    use skrifa::{FontRef, MetadataProvider};

    use super::*;
    use crate::cff::roundtrip_tests::{assert_font_matches, test_font};

    fn font_with_codepoints(upem: u16, scale: f64, many: usize) -> Font {
        let mut f = test_font(upem, scale, many);
        // test_font gives codepoints to A, space, o, O; add a few more incl. > U+FFFF.
        let n = f.glyphs.len();
        f.glyphs[n - 1].codepoints = vec!['\u{1F600}'];
        f.glyphs[5].codepoints = vec!['\u{E000}'];
        f
    }

    #[test]
    fn otf_has_expected_tables_and_flavor() {
        let font = font_with_codepoints(1000, 1.0, 10);
        let data = build_otf(&font).unwrap();
        assert_eq!(&data[..4], b"OTTO");
        let fref = FontRef::new(&data).unwrap();
        let tags: Vec<String> = fref.table_directory.table_records().iter().map(|r| r.tag().to_string()).collect();
        for t in ["CFF ", "OS/2", "cmap", "head", "hhea", "hmtx", "maxp", "name", "post"] {
            assert!(tags.iter().any(|x| x == t), "missing {t}: {tags:?}");
        }
        assert!(!tags.iter().any(|x| x == "glyf" || x == "loca"));
        // maxp 0.5
        let maxp = fref.table_data(skrifa::raw::types::Tag::new(b"maxp")).unwrap();
        assert_eq!(&maxp.as_bytes()[..4], &[0, 0, 0x50, 0]);
        assert_eq!(&maxp.as_bytes()[4..6], &(font.glyphs.len() as u16).to_be_bytes());
    }

    #[test]
    fn otf_roundtrip_through_skrifa() {
        for (upem, scale) in [(1000u16, 1.0f64), (2048, 2.048), (1024, 1.024)] {
            let font = font_with_codepoints(upem, scale, 60);
            let data = build_otf(&font).unwrap();
            assert_font_matches(&font, &data);

            let fref = FontRef::new(&data).unwrap();
            assert_eq!(fref.head().unwrap().units_per_em(), upem);
            let cmap = fref.charmap();
            for (cp, gid) in font.cmap() {
                assert_eq!(cmap.map(cp).map(|g| g.to_u32()), Some(u32::from(gid)), "cmap {cp:?}");
            }
            let ps = fref.localized_strings(StringId::POSTSCRIPT_NAME).next().map(|s| s.to_string());
            assert_eq!(ps.as_deref(), Some("RoundTrip-Regular"));
            let family = fref.localized_strings(StringId::FAMILY_NAME).next().map(|s| s.to_string());
            assert_eq!(family.as_deref(), Some("Round Trip"));
        }
    }

    #[test]
    fn otf_is_deterministic() {
        let font = font_with_codepoints(1000, 1.0, 30);
        assert_eq!(build_otf(&font).unwrap(), build_otf(&font).unwrap());
    }

    #[test]
    fn otf_rejects_empty_font() {
        let mut font = font_with_codepoints(1000, 1.0, 0);
        font.glyphs.clear();
        assert!(build_otf(&font).is_err());
    }

    fn fonttools_available() -> bool {
        Command::new("python3")
            .args(["-I", "-c", "import fontTools"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    const CHECK_SCRIPT: &str = r#"
import sys
from fontTools.ttLib import TTFont
from fontTools.pens.boundsPen import BoundsPen

font = TTFont(sys.argv[1])
assert font.sfntVersion == "OTTO", font.sfntVersion
upem = int(sys.argv[3])
assert font["head"].unitsPerEm == upem
expected = []
for line in open(sys.argv[2], encoding="utf-8"):
    name, adv, *bb = line.split()
    expected.append((name, int(adv), None if bb[0] == "-" else [float(x) for x in bb]))
order = font.getGlyphOrder()
assert order == [e[0] for e in expected], (order[:6], [e[0] for e in expected][:6])
gs = font.getGlyphSet()
cff = font["CFF "].cff
top = cff.topDictIndex[0]
assert cff.fontNames[0] == font["name"].getDebugName(6), (cff.fontNames, font["name"].getDebugName(6))
union = None
for name, adv, bb in expected:
    assert font["hmtx"][name][0] == adv, (name, font["hmtx"][name], adv)
    assert gs[name].width == adv, (name, gs[name].width, adv)
    pen = BoundsPen(gs)
    gs[name].draw(pen)
    if bb is None:
        assert pen.bounds is None, (name, pen.bounds)
    else:
        assert pen.bounds is not None, name
        for got, want in zip(pen.bounds, bb):
            assert abs(got - want) <= 1.01, (name, pen.bounds, bb)
        union = bb if union is None else [min(union[0], bb[0]), min(union[1], bb[1]), max(union[2], bb[2]), max(union[3], bb[3])]
fb = list(top.FontBBox)
for got, want in zip(fb, union):
    assert abs(got - want) <= 2.0, (fb, union)
cmap = font.getBestCmap()
assert cmap[0x41] == "A" and cmap[0x20] == "space", cmap
if upem != 1000:
    assert abs(top.FontMatrix[0] - 1.0 / upem) < 1e-9, top.FontMatrix
print("OK")
"#;

    fn expected_listing(font: &Font) -> String {
        font.glyphs
            .iter()
            .map(|g| match g.bounds() {
                Some(b) => format!("{} {} {} {} {} {}\n", g.name, g.advance, b.x0, b.y0, b.x1, b.y1),
                None => format!("{} {} - - - -\n", g.name, g.advance),
            })
            .collect()
    }

    fn run_python(args: &[&str]) -> std::process::Output {
        Command::new("python3").arg("-I").args(args).output().expect("run python3")
    }

    #[test]
    fn fonttools_dump_is_clean_and_matches_input() {
        if !fonttools_available() {
            eprintln!("skipping: python3 fontTools not available");
            return;
        }
        for (upem, scale) in [(1000u16, 1.0f64), (2048, 2.048)] {
            let font = font_with_codepoints(upem, scale, 120);
            let dir = tempfile::tempdir().unwrap();
            let otf = dir.path().join("t.otf");
            let exp = dir.path().join("expected.txt");
            let ttx = dir.path().join("t.ttx");
            std::fs::write(&otf, build_otf(&font).unwrap()).unwrap();
            std::fs::write(&exp, expected_listing(&font)).unwrap();

            let out = run_python(&["-m", "fontTools.ttx", "-q", "-o", path_str(&ttx), path_str(&otf)]);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "ttx failed: {stderr}");
            for bad in ["WARNING", "ERROR", "Traceback", "corrupt", "unknown"] {
                assert!(!stderr.contains(bad), "ttx reported `{bad}` for upem {upem}:\n{stderr}");
            }
            assert!(ttx.exists());

            let out = run_python(&["-c", CHECK_SCRIPT, path_str(&otf), path_str(&exp), &upem.to_string()]);
            assert!(
                out.status.success(),
                "fontTools comparison failed (upem {upem}):\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(String::from_utf8_lossy(&out.stdout).contains("OK"));
        }
    }

    fn path_str(p: &Path) -> &str {
        p.to_str().expect("utf-8 temp path")
    }
}
