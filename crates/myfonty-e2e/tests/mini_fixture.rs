//! The committed `tests/fixtures/mini` set: a tiny, license-clean folder that must always build.
//! Regenerate it with `cargo test -p myfonty-e2e --test mini_fixture -- --ignored regenerate`.

use myfonty_core::Format;
use myfonty_e2e::check::*;
use myfonty_e2e::fixtures::{self, Layout};
use myfonty_e2e::harness::*;

fn mini_dir() -> std::path::PathBuf {
    fixtures_dir().join("mini")
}

#[test]
#[ignore = "rewrites tests/fixtures/mini; run manually when the fixture generator changes"]
fn regenerate() {
    let dir = mini_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "svg") {
            std::fs::remove_file(p).unwrap();
        }
    }
    fixtures::write_chars(&dir, &fixtures::mini_chars(), Layout::Tight);
    let lig = fixtures::Spec { kind: fixtures::Kind::Rect, w: 52.0, h: 64.0, below: 0.0 };
    std::fs::write(dir.join("f_i.svg"), fixtures::svg_for(lig, Layout::Tight, false)).unwrap();
    std::fs::write(dir.join("myfonty.toml"), fixtures::MINI_CONFIG).unwrap();
}

#[test]
fn committed_fixture_is_small_and_complete() {
    let dir = mini_dir();
    let svgs: Vec<_> = std::fs::read_dir(&dir)
        .expect("tests/fixtures/mini exists")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "svg"))
        .collect();
    assert!((20..=40).contains(&svgs.len()), "mini fixture should hold 20..=40 SVGs, has {}", svgs.len());
    for e in &svgs {
        assert!(e.metadata().unwrap().len() < 1024, "{:?} is not tiny", e.file_name());
    }
    assert!(dir.join("myfonty.toml").exists());
}

#[test]
fn builds_from_toml_with_all_formats() {
    let mut cfg = myfonty_core::load_config(&mini_dir().join("myfonty.toml")).expect("load mini config");
    let tmp = tempfile::tempdir().unwrap();
    cfg.output.dir = tmp.path().join("dist");
    let report = build(&cfg);
    assert_eq!(report.family, "Mini Fixture");
    assert!(errors(&report.diagnostics).is_empty(), "{:?}", report.diagnostics);
    for f in Format::ALL {
        assert!(artifact_path(&report, f).exists());
    }
    let ttf = read_artifact(&report, Format::Ttf);
    assert_container_valid(&ttf);
    let font = Sfnt::parse(&ttf);
    font.assert_sane(report.glyph_count);
    for c in fixtures::mini_chars() {
        assert!(font.gid(c).is_some(), "{c:?} missing");
    }
    assert!(font.gsub_features().iter().any(|t| t == "liga"));
    let h = font.bounds_of('H');
    assert!((h.height() - 700.0).abs() < 14.0 && h.y_min.abs() < 3.0);
}
