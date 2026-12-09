//! Kerning end to end: the mini fixture builds with GPOS `kern` exactly when pairs exist, and
//! manual `[[kerning]]` pairs always reach every font flavour.

use myfonty_core::{Config, Format, KernOverride, KerningMode};
use myfonty_e2e::check::*;
use myfonty_e2e::harness::*;

fn mini_config(out: &std::path::Path) -> Config {
    let mut cfg = myfonty_core::load_config(&fixtures_dir().join("mini/myfonty.toml")).expect("load mini config");
    cfg.input.dir = fixtures_dir().join("mini");
    cfg.output.dir = out.to_path_buf();
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff2].into_iter().collect();
    cfg
}

fn pair(l: &str, r: &str, v: i16) -> KernOverride {
    KernOverride { left: l.into(), right: r.into(), value: v }
}

#[test]
fn manual_pairs_become_a_gpos_kern_feature_in_ttf_and_otf() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = mini_config(&tmp.path().join("dist"));
    cfg.spacing.kerning = KerningMode::Off;
    cfg.kerning = vec![pair("L", "o", -40), pair("x", "z", 25)];
    let report = build(&cfg);
    assert!(errors(&report.diagnostics).is_empty(), "{:?}", report.diagnostics);
    assert_eq!(report.kerning_pairs, 2, "only the two manual pairs");
    for f in [Format::Ttf, Format::Otf] {
        let bytes = read_artifact(&report, f);
        let font = Sfnt::parse(&bytes);
        font.assert_sane(report.glyph_count);
        assert!(font.has_table(b"GPOS"), "{f:?} has no GPOS");
        assert!(font.gpos_features().iter().any(|t| t == "kern"), "{f:?}: {:?}", font.gpos_features());
        assert!(font.kern_lookup_count() >= 1, "{f:?}: the kern feature has no lookup");
        assert!(font.gsub_features().iter().any(|t| t == "liga"), "kerning must not disturb GSUB");
    }
    assert_container_valid(&read_artifact(&report, Format::Ttf));
}

#[test]
fn no_pairs_means_no_kern_feature() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = mini_config(&tmp.path().join("dist"));
    cfg.spacing.kerning = KerningMode::Off;
    let report = build(&cfg);
    assert_eq!(report.kerning_pairs, 0);
    let font_bytes = read_artifact(&report, Format::Ttf);
    let font = Sfnt::parse(&font_bytes);
    assert!(!font.gpos_features().iter().any(|t| t == "kern"));
}

#[test]
fn automatic_kerning_and_the_report_agree() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = mini_config(&tmp.path().join("dist"));
    assert_eq!(cfg.spacing.kerning, KerningMode::Auto);
    let report = build(&cfg);
    let preview = myfonty_core::preview(&cfg).unwrap();
    assert_eq!(report.kerning_pairs, preview.kerning_count, "preview shows what the build writes");
    let bytes = read_artifact(&report, Format::Ttf);
    let font = Sfnt::parse(&bytes);
    assert_eq!(
        font.gpos_features().iter().any(|t| t == "kern"),
        report.kerning_pairs > 0,
        "`kern` exists exactly when pairs exist"
    );
}

#[test]
fn builds_are_reproducible_with_kerning() {
    let tmp = tempfile::tempdir().unwrap();
    let mut a = mini_config(&tmp.path().join("a"));
    a.kerning = vec![pair("L", "o", -40)];
    let mut b = a.clone();
    b.output.dir = tmp.path().join("b");
    let (ra, rb) = (build(&a), build(&b));
    for f in [Format::Ttf, Format::Otf, Format::Woff2] {
        assert_eq!(read_artifact(&ra, f), read_artifact(&rb, f), "{f:?} differs between identical builds");
    }
}
