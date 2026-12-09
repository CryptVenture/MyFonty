//! End-to-end: synthetic SVG folder -> `myfonty_core::build` -> verify every format.

use std::collections::BTreeSet;

use myfonty_core::{ConflictPolicy, Error, Format, Severity};
use myfonty_e2e::check::*;
use myfonty_e2e::fixtures::{self, Layout};
use myfonty_e2e::harness::*;

fn all_font_formats() -> [Format; 6] {
    Format::ALL
}

// ---------------------------------------------------------------------------------------------
// All six formats, both layouts
// ---------------------------------------------------------------------------------------------

fn build_and_check_all_formats(layout: Layout) {
    let (project, glyphs) = Project::alphabet(layout);
    let cfg = project.config("dist");
    let report = build(&cfg);

    assert!(errors(&report.diagnostics).is_empty(), "error diagnostics: {:?}", report.diagnostics);
    assert_eq!(report.family, FAMILY);
    assert_eq!(report.subfamily, "Regular");
    for f in all_font_formats() {
        let a =
            report.artifacts.iter().find(|a| a.format == Some(f)).unwrap_or_else(|| panic!("missing {f:?} artifact"));
        assert!(a.size > 100, "{f:?} suspiciously small: {} bytes", a.size);
        let on_disk = std::fs::metadata(report.output_dir.join(&a.file_name)).unwrap().len();
        assert_eq!(on_disk, a.size, "{}: reported size != file size", a.file_name);
        assert!(a.file_name.ends_with(f.extension()));
    }
    assert!(report.artifacts.iter().any(|a| a.file_name == "myfonty.json"), "missing manifest");

    let ttf = read_artifact(&report, Format::Ttf);
    let otf = read_artifact(&report, Format::Otf);
    assert_container_valid(&ttf);
    assert_container_valid(&otf);
    assert_eq!(&ttf[0..4], &[0, 1, 0, 0], "TTF must use sfnt version 0x00010000");
    assert_eq!(&otf[0..4], b"OTTO", "OTF must use the OTTO tag");

    let t = Sfnt::parse(&ttf);
    let o = Sfnt::parse(&otf);
    t.assert_sane(report.glyph_count);
    o.assert_sane(report.glyph_count);
    assert!(t.has_table(b"glyf") && t.has_table(b"loca") && !t.has_table(b"CFF "));
    assert!(o.has_table(b"CFF ") && !o.has_table(b"glyf"));
    for tag in [b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"name", b"OS/2", b"post"] {
        assert!(t.has_table(tag) && o.has_table(tag), "missing required table {}", String::from_utf8_lossy(tag));
    }
    assert_eq!(t.family_name().as_deref(), Some(FAMILY));
    assert_eq!(o.family_name().as_deref(), Some(FAMILY));

    // cmap coverage and TTF/OTF parity.
    for g in &glyphs {
        let tg = t.gid(g.ch).unwrap_or_else(|| panic!("{} (U+{:04X}) missing from TTF cmap", g.stem, g.ch as u32));
        let og = o.gid(g.ch).unwrap_or_else(|| panic!("{} (U+{:04X}) missing from OTF cmap", g.stem, g.ch as u32));
        assert_eq!(tg, og, "glyph order differs between TTF and OTF for {:?}", g.ch);
        assert_eq!(t.advance(tg), o.advance(og), "advance differs for {:?}", g.ch);
        assert!(t.bounds(tg).is_some(), "{:?} has no outline", g.ch);
    }
    assert!(t.gid(' ').is_some(), "space is generated");
    assert!(t.gid('\u{a0}').is_some(), "nbspace is generated");
    assert!(t.bounds(skrifa::GlyphId::NOTDEF).is_some(), ".notdef must be a visible box");

    // WOFF decodes back to the identical tables.
    let woff = read_artifact(&report, Format::Woff);
    let (flavor, woff_tables) = decode_woff(&woff);
    assert_eq!(flavor, 0x0001_0000);
    assert_eq!(woff_tables, tables(&ttf), "WOFF tables differ from the TTF");

    assert_woff2_header(&read_artifact(&report, Format::Woff2), 0x0001_0000);
    assert_eot_header(&read_artifact(&report, Format::Eot), &ttf);

    let svg = String::from_utf8(read_artifact(&report, Format::Svg)).expect("SVG font is UTF-8");
    assert!(svg.contains("<font") && svg.contains("<font-face") && svg.contains("unicode="), "not an SVG font");
    assert!(svg.matches("<glyph ").count() >= glyphs.len());

    // Companion files.
    let css = std::fs::read_to_string(report.output_dir.join(format!("{}.css", t_basename(&report)))).expect("css");
    assert!(
        css.contains("@font-face") && css.contains(FAMILY) && css.contains("woff2") && css.contains("font-display")
    );
    let manifest = std::fs::read_to_string(report.output_dir.join("myfonty.json")).unwrap();
    serde_json::from_str::<serde_json::Value>(&manifest).expect("manifest is valid JSON");

    // Our own validator accepts both fonts.
    for (name, bytes) in [("ttf", &ttf), ("otf", &otf)] {
        let errs: Vec<_> =
            myfonty_sfnt::validate(bytes).into_iter().filter(|d| d.severity == Severity::Error).collect();
        assert!(errs.is_empty(), "validate({name}) reported errors: {errs:?}");
    }
}

fn t_basename(report: &myfonty_core::BuildReport) -> String {
    let ttf = report.artifacts.iter().find(|a| a.format == Some(Format::Ttf)).unwrap();
    ttf.file_name.trim_end_matches(".ttf").to_string()
}

#[test]
fn all_formats_tight_viewboxes() {
    build_and_check_all_formats(Layout::Tight);
}

#[test]
fn all_formats_shared_frame() {
    build_and_check_all_formats(Layout::Frame);
}

// ---------------------------------------------------------------------------------------------
// Placement heuristics (docs/PLACEMENT.md)
// ---------------------------------------------------------------------------------------------

fn relative(v: f32, reference: f32) -> f32 {
    v / reference
}

fn assert_close(actual: f32, expected: f32, tol: f32, what: &str) {
    assert!((actual - expected).abs() <= tol, "{what}: expected {expected} +/- {tol}, got {actual}");
}

/// Scale-free vertical placement checks: valid for tight (recovered baseline) and frame layouts.
fn check_placement(layout: Layout, format: Format) {
    let (project, _) = Project::alphabet(layout);
    let mut cfg = project.config("dist");
    // This test pins placement geometry; optical spacing has its own tests (tests/kerning.rs, import/spacing.rs).
    cfg.spacing.mode = myfonty_core::SpacingMode::Uniform;
    let report = build(&cfg);
    let bytes = read_artifact(&report, format);
    let f = Sfnt::parse(&bytes);
    let h = f.bounds_of('H');
    let cap = h.height();

    assert_close(h.y_min, 0.0, 3.0, "H sits on the baseline");
    assert_close(f.bounds_of('x').y_min, 0.0, 3.0, "x sits on the baseline");
    assert_close(f.bounds_of('I').y_min, 0.0, 3.0, "I sits on the baseline");
    assert_close(f.bounds_of('.').y_min, 0.0, 3.0, "period sits on the baseline");
    assert_close(relative(f.bounds_of('x').y_max, cap), 42.0 / 60.0, 0.03, "x-height / cap-height");
    assert_close(relative(f.bounds_of('l').y_max, cap), 64.0 / 60.0, 0.03, "ascender / cap-height");

    // Descenders hang below the baseline with the top aligned to the x-height.
    for c in ['g', 'p', 'q', 'y'] {
        let b = f.bounds_of(c);
        assert_close(relative(b.y_min, cap), -18.0 / 60.0, 0.04, &format!("descender of {c}"));
        assert_close(relative(b.y_max, cap), 42.0 / 60.0, 0.04, &format!("top of {c}"));
    }
    // Round glyphs overshoot on both sides (about 1/60 of the cap height).
    let o = f.bounds_of('O');
    assert!(o.y_min < -0.004 * cap && o.y_max > h.y_max + 0.004 * cap, "O must overshoot: {o:?} vs H {h:?}");
    assert_close(relative(-o.y_min, cap), 1.0 / 60.0, 0.015, "O bottom overshoot");
    // Punctuation and operators.
    assert_close(relative(f.bounds_of(',').y_min, cap), -8.0 / 60.0, 0.04, "comma tail");
    assert_close(relative(f.bounds_of('-').y_min, cap), 19.0 / 60.0, 0.05, "hyphen on the x-height axis");
    assert_close(relative(f.bounds_of('+').y_min, cap), 16.0 / 60.0, 0.05, "plus centred on the cap axis");
    // The stroked plus must come out as a filled outline of the stroke's size (28 x 28 design units).
    let plus = f.bounds_of('+');
    assert_close(relative(plus.width(), cap), 28.0 / 60.0, 0.03, "plus width incl. stroke");
    assert_close(relative(plus.height(), cap), 28.0 / 60.0, 0.03, "plus height incl. stroke");

    match layout {
        Layout::Tight => {
            // Absolute checks: tight mode scales the capitals to `cap_height` (default 700).
            assert_close(cap, 700.0, 14.0, "cap height in font units");
            let sb = 50.0;
            assert_close(h.x_min, sb, 6.0, "left side bearing of H");
            let (gh, gi, gm) = (f.gid('H').unwrap(), f.gid('I').unwrap(), f.gid('M').unwrap());
            assert_close(f.advance(gh), h.width() + 2.0 * sb, 10.0, "advance(H) = ink + 2*sb");
            assert!(f.advance(gi) < f.advance(gh) && f.advance(gh) < f.advance(gm), "advances must follow ink widths");
        }
        Layout::Frame => {
            // Frame mode keeps the designer's sidebearings: one shared advance of 100 design units.
            let adv = |c| f.advance(f.gid(c).unwrap());
            assert_eq!(adv('H'), adv('I'));
            assert_eq!(adv('H'), adv('M'));
            assert_close(adv('H') / cap, 100.0 / 60.0, 0.06, "advance / cap height");
            assert!(f.bounds_of('I').x_min > f.bounds_of('M').x_min, "narrow glyphs are centred in the frame");
        }
    }
}

#[test]
fn placement_tight_ttf() {
    check_placement(Layout::Tight, Format::Ttf);
}

#[test]
fn placement_tight_otf() {
    check_placement(Layout::Tight, Format::Otf);
}

#[test]
fn placement_frame_ttf() {
    check_placement(Layout::Frame, Format::Ttf);
}

#[test]
fn placement_frame_otf() {
    check_placement(Layout::Frame, Format::Otf);
}

#[test]
fn font_level_metrics_follow_the_drawing() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let report = build(&project.config("dist"));
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    use skrifa::raw::TableProvider;
    let os2 = f.font.os2().unwrap();
    assert_close(os2.s_cap_height().unwrap() as f32, 700.0, 15.0, "OS/2 sCapHeight");
    assert_close(os2.sx_height().unwrap() as f32, 490.0, 25.0, "OS/2 sxHeight");
    let head = f.font.head().unwrap();
    assert_eq!(head.units_per_em(), 1000);
    assert_eq!(f.font.hhea().unwrap().ascender().to_i16(), 800);
    assert_eq!(f.font.hhea().unwrap().descender().to_i16(), -200);
}

// ---------------------------------------------------------------------------------------------
// Naming conventions end to end
// ---------------------------------------------------------------------------------------------

#[test]
fn naming_conventions_ligature_alternates_and_unmapped() {
    let (project, glyphs) = Project::alphabet(Layout::Tight);
    let report = build(&project.config("dist"));

    // Every naming style resolved to the intended codepoint.
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    for (stem, ch) in [
        ("upper_k", 'K'),
        ("capital-Q", 'Q'),
        ("0x59", 'Y'),
        ("u0058", 'X'),
        ("uni005A", 'Z'),
        ("U+0041", 'A'),
        ("period", '.'),
        ("comma", ','),
        ("hyphen", '-'),
        ("\u{20ac}", '\u{20ac}'),
        ("e\u{301}", '\u{e9}'),
    ] {
        assert!(glyphs.iter().any(|g| g.stem == stem && g.ch == ch), "fixture lost {stem}");
        assert!(f.gid(ch).is_some(), "file `{stem}` should map to U+{:04X}", ch as u32);
    }

    // Ligature, alternates, unmappable.
    let names = f.glyph_names();
    for want in ["f_i", "a.alt", "g.ss01", "logo"] {
        assert!(names.iter().any(|n| n == want), "glyph `{want}` missing; have {names:?}");
    }
    let features = f.gsub_features();
    assert!(features.iter().any(|t| t == "liga"), "GSUB liga missing: {features:?}");
    assert!(features.iter().any(|t| t == "ss01"), "GSUB ss01 missing: {features:?}");
    let mapped: BTreeSet<_> = f.mapped_glyphs();
    for unencoded in ["a.alt", "logo", "f_i", "g.ss01"] {
        let gid = f.gid_by_name(unencoded).unwrap();
        assert!(!mapped.contains(&gid), "`{unencoded}` must stay unencoded");
    }
    let d = report.diagnostics.iter().find(|d| d.code == "MF013").expect("MF013 for logo.svg");
    assert_eq!(d.severity, Severity::Warning);
    assert!(d.file.as_ref().is_some_and(|p| p.ends_with("logo.svg")) || d.message.contains("logo"));

    // OTF carries the same features.
    let otf = read_artifact(&report, Format::Otf);
    let o = Sfnt::parse(&otf);
    assert!(o.gsub_features().iter().any(|t| t == "liga"));
}

#[test]
fn features_can_be_switched_off() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("dist");
    cfg.features.ligatures = false;
    cfg.features.alternates = false;
    let report = build(&cfg);
    let ttf = read_artifact(&report, Format::Ttf);
    let features = Sfnt::parse(&ttf).gsub_features();
    assert!(!features.iter().any(|t| t == "liga" || t == "ss01"), "features should be off: {features:?}");
}

#[test]
fn unmapped_files_are_errors_in_strict_mode() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("dist");
    cfg.strict = true;
    match myfonty_core::build(&cfg, &myfonty_core::NullSink) {
        Err(Error::Diagnostics(d)) => assert!(d.iter().any(|d| d.code == "MF013"), "{d:?}"),
        other => panic!("strict build must fail on MF013, got {:?}", other.map(|r| r.diagnostics)),
    }
    assert!(!cfg.output.dir.join("myfonty.json").exists(), "nothing may be written when the build fails");
}

#[test]
fn pua_option_encodes_unmapped_glyphs() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("dist");
    cfg.input.pua = true;
    let report = build(&cfg);
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    let gid = f.gid_by_name("logo").unwrap();
    let pua: Vec<_> = f.mappings().into_iter().filter(|(c, g)| *g == gid && (0xE000..=0xF8FF).contains(c)).collect();
    assert_eq!(pua.len(), 1, "logo should get exactly one PUA codepoint");
}

#[test]
fn duplicate_codepoints_are_a_conflict_unless_resolved() {
    let project = Project::empty();
    fixtures::write_chars(&project.input, &['H', 'E'], Layout::Tight);
    // `A.svg` and `U+0041.svg` both mean U+0041, with different sizes.
    let small = fixtures::svg_for(
        fixtures::Spec { kind: fixtures::Kind::Rect, w: 20.0, h: 60.0, below: 0.0 },
        Layout::Tight,
        false,
    );
    let large = fixtures::svg_for(
        fixtures::Spec { kind: fixtures::Kind::Rect, w: 50.0, h: 60.0, below: 0.0 },
        Layout::Tight,
        false,
    );
    // `--prefer largest` compares file sizes, so make the wide file clearly the bigger one.
    let large = format!("{large}<!-- {} -->\n", "padding ".repeat(20));
    std::fs::write(project.input.join("A.svg"), small).unwrap();
    std::fs::write(project.input.join("U+0041.svg"), large).unwrap();

    let cfg = project.config("dist");
    match myfonty_core::build(&cfg, &myfonty_core::NullSink) {
        Err(Error::Diagnostics(d)) => {
            let c = d.iter().find(|d| d.code == "MF011").unwrap_or_else(|| panic!("expected MF011, got {d:?}"));
            assert!(
                c.message.contains("A.svg") && c.message.contains("U+0041.svg"),
                "message must name both files: {}",
                c.message
            );
        }
        other => panic!("conflict must fail the build, got {:?}", other.map(|r| r.diagnostics)),
    }

    let widest = |policy| {
        let mut cfg = project.config("dist-resolved");
        cfg.input.prefer = policy;
        let report = build(&cfg);
        let ttf = read_artifact(&report, Format::Ttf);
        Sfnt::parse(&ttf).bounds_of('A').width()
    };
    let largest = widest(ConflictPolicy::Largest);
    let first = widest(ConflictPolicy::First);
    let last = widest(ConflictPolicy::Last);
    // "first" = A.svg (20 wide), "last" and "largest" = U+0041.svg (50 wide).
    assert!(first < last * 0.6, "first={first} last={last}: the two files must give different widths");
    assert_eq!(largest, last, "largest = bigger file = U+0041.svg");
}

#[test]
fn case_only_collisions_are_reported_on_case_sensitive_disks() {
    let project = Project::empty();
    if !fs_is_case_sensitive(project.tmp.path()) {
        eprintln!("SKIP: this filesystem is case-insensitive (a.svg and A.svg cannot coexist)");
        return;
    }
    fixtures::write_chars(&project.input, &['H'], Layout::Tight);
    for stem in ["a", "A"] {
        let spec = fixtures::spec_for(if stem == "a" { 'a' } else { 'A' }).unwrap();
        std::fs::write(project.input.join(format!("{stem}.svg")), fixtures::svg_for(spec, Layout::Tight, false))
            .unwrap();
    }
    let scan = myfonty_core::scan(&project.config("dist")).expect("scan");
    let d = scan
        .diagnostics
        .iter()
        .find(|d| d.code == "MF012")
        .unwrap_or_else(|| panic!("expected MF012: {:?}", scan.diagnostics));
    assert_eq!(d.severity, Severity::Warning);
    // Still builds: both glyphs are distinct codepoints.
    let report = build(&project.config("dist"));
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    assert!(f.gid('a').is_some() && f.gid('A').is_some());
}

#[test]
fn overrides_in_config_map_files_and_ignore_others() {
    let project = Project::empty();
    fixtures::write_chars(&project.input, &['H', 'E', 'x'], Layout::Tight);
    // A file that is unmappable by name, mapped explicitly; one file that is ignored.
    let spec = fixtures::spec_for('O').unwrap();
    std::fs::write(project.input.join("logo.svg"), fixtures::svg_for(spec, Layout::Tight, false)).unwrap();
    std::fs::write(project.input.join("draft.svg"), fixtures::svg_for(spec, Layout::Tight, false)).unwrap();
    let mut cfg = project.config("dist");
    cfg.glyphs
        .insert("logo".into(), myfonty_core::GlyphOverride { unicode: Some("U+0040".into()), ..Default::default() });
    cfg.glyphs.insert("draft".into(), myfonty_core::GlyphOverride { ignore: true, ..Default::default() });
    cfg.glyphs.insert("x".into(), myfonty_core::GlyphOverride { advance: Some(777), ..Default::default() });
    let report = build(&cfg);
    assert!(
        !has_code(&report.diagnostics, "MF013"),
        "explicit map and ignore must silence MF013: {:?}",
        report.diagnostics
    );
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    assert!(f.gid('@').is_some(), "logo.svg mapped to U+0040");
    assert_eq!(f.advance(f.gid('x').unwrap()), 777.0);
    assert!(!f.glyph_names().iter().any(|n| n == "draft"), "ignored file must not become a glyph");
}

// ---------------------------------------------------------------------------------------------
// Output selection, determinism, preview consistency
// ---------------------------------------------------------------------------------------------

#[test]
fn only_requested_formats_are_written() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("dist");
    cfg.output.formats = [Format::Woff2].into();
    cfg.output.basename = Some("Custom".into());
    cfg.web.specimen = false;
    let report = build(&cfg);
    let mut files: Vec<String> = std::fs::read_dir(&cfg.output.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, ["Custom.css", "Custom.woff2", "myfonty.json"]);
    assert_eq!(report.artifacts.iter().filter(|a| a.format.is_some()).count(), 1);
    let css = std::fs::read_to_string(cfg.output.dir.join("Custom.css")).unwrap();
    assert!(css.contains("Custom.woff2") && !css.contains(".ttf"), "{css}");
}

#[test]
fn css_respects_prefix_display_and_unicode_range() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("dist");
    cfg.web.url_prefix = "/assets/fonts/".into();
    cfg.web.font_display = myfonty_core::FontDisplay::Optional;
    cfg.web.unicode_range = true;
    let report = build(&cfg);
    let css = std::fs::read_to_string(report.output_dir.join(format!("{}.css", t_basename(&report)))).unwrap();
    assert!(css.contains("url(\"/assets/fonts/") || css.contains("url(/assets/fonts/"), "{css}");
    assert!(css.contains("font-display: optional") || css.contains("font-display:optional"), "{css}");
    assert!(css.contains("unicode-range"), "{css}");
}

#[test]
fn builds_are_byte_for_byte_reproducible() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let a = build(&project.config("run-a"));
    let b = build(&project.config("run-b"));
    let list = |dir: &std::path::Path| -> Vec<String> {
        let mut v: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let names = list(&a.output_dir);
    assert_eq!(names, list(&b.output_dir));
    assert!(names.len() >= 8);
    for n in names {
        let (x, y) = (std::fs::read(a.output_dir.join(&n)).unwrap(), std::fs::read(b.output_dir.join(&n)).unwrap());
        assert!(x == y, "{n} differs between two builds with the same timestamp ({} vs {} bytes)", x.len(), y.len());
    }
}

#[test]
fn timestamp_is_written_into_head() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let mut cfg = project.config("a");
    cfg.output.timestamp = Some(TIMESTAMP);
    let report = build(&cfg);
    let ttf = read_artifact(&report, Format::Ttf);
    let head = Sfnt::parse(&ttf).font;
    use skrifa::raw::TableProvider;
    // head.created is seconds since 1904-01-01.
    let mac_epoch_offset = 2_082_844_800i64;
    assert_eq!(head.head().unwrap().created().as_secs(), TIMESTAMP + mac_epoch_offset);
    assert_eq!(head.head().unwrap().modified().as_secs(), TIMESTAMP + mac_epoch_offset);
    // A different timestamp changes the font (and only then).
    cfg.output.dir = project.tmp.path().join("b");
    cfg.output.timestamp = Some(TIMESTAMP + 86_400);
    let other = build(&cfg);
    assert_ne!(ttf, read_artifact(&other, Format::Ttf));
}

#[test]
fn outlines_match_the_preview_geometry() {
    use myfonty_core::kurbo::{BezPath, Shape};
    let (project, _) = Project::alphabet(Layout::Tight);
    let cfg = project.config("dist");
    let preview = myfonty_core::preview(&cfg).expect("preview");
    let report = build(&cfg);
    for format in [Format::Ttf, Format::Otf] {
        let bytes = read_artifact(&report, format);
        let f = Sfnt::parse(&bytes);
        let names = f.glyph_names();
        let mut compared = 0;
        for g in preview.glyphs.iter().filter(|g| !g.path_d.is_empty()) {
            let gid =
                names.iter().position(|n| *n == g.name).unwrap_or_else(|| panic!("{} missing from {format:?}", g.name));
            let want = BezPath::from_svg(&g.path_d).expect("preview path").bounding_box();
            let got = f.bounds(skrifa::GlyphId::new(gid as u32)).unwrap_or_else(|| panic!("{} has no outline", g.name));
            // preview paths are y-down.
            let tol = 2.5;
            assert_close(got.x_min, want.x0 as f32, tol, &format!("{} xMin ({format:?})", g.name));
            assert_close(got.x_max, want.x1 as f32, tol, &format!("{} xMax ({format:?})", g.name));
            assert_close(got.y_min, -want.y1 as f32, tol, &format!("{} yMin ({format:?})", g.name));
            assert_close(got.y_max, -want.y0 as f32, tol, &format!("{} yMax ({format:?})", g.name));
            assert_eq!(f.advance(skrifa::GlyphId::new(gid as u32)), g.advance as f32, "{} advance", g.name);
            compared += 1;
        }
        assert!(compared > 60, "only compared {compared} glyphs");
    }
}

#[test]
fn validate_file_accepts_built_fonts() {
    let (project, _) = Project::alphabet(Layout::Frame);
    let report = build(&project.config("dist"));
    for format in [Format::Ttf, Format::Otf] {
        let diags = myfonty_core::validate_file(&artifact_path(&report, format)).expect("validate_file");
        assert!(errors(&diags).is_empty(), "{format:?}: {diags:?}");
    }
}

#[test]
fn validator_rejects_corrupt_fonts() {
    let (project, _) = Project::alphabet(Layout::Tight);
    let report = build(&project.config("dist"));
    let good = read_artifact(&report, Format::Ttf);
    assert!(errors(&myfonty_sfnt::validate(&good)).is_empty());
    // Not a font at all.
    assert!(!errors(&myfonty_sfnt::validate(b"definitely not a font")).is_empty());
    // Truncated file.
    assert!(!errors(&myfonty_sfnt::validate(&good[..good.len() / 2])).is_empty());
    // Flipped byte inside a table breaks its checksum.
    let mut bad = good.clone();
    let recs = table_records(&bad);
    let hmtx = recs.iter().find(|r| &r.tag == b"hmtx").unwrap();
    bad[hmtx.offset + 2] ^= 0xFF;
    assert!(!myfonty_sfnt::validate(&bad).is_empty(), "checksum corruption must be reported");
}

#[test]
fn empty_and_missing_folders_fail_cleanly() {
    let project = Project::empty();
    let cfg = project.config("dist");
    assert!(myfonty_core::build(&cfg, &myfonty_core::NullSink).is_err(), "an empty folder cannot produce a font");
    let mut missing = project.config("dist2");
    missing.input.dir = project.tmp.path().join("does-not-exist");
    assert!(myfonty_core::build(&missing, &myfonty_core::NullSink).is_err());
}

#[test]
fn broken_svg_is_reported_not_panicked() {
    let project = Project::empty();
    fixtures::write_chars(&project.input, &['H', 'E', 'L'], Layout::Tight);
    std::fs::write(project.input.join("x.svg"), "<svg this is not xml").unwrap();
    std::fs::write(
        project.input.join("y.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"></svg>",
    )
    .unwrap();
    // A broken file is skipped with a warning; the build still succeeds with the good glyphs.
    let report = myfonty_core::build(&project.config("dist"), &myfonty_core::NullSink)
        .unwrap_or_else(|e| panic!("a single unparsable SVG must not abort the build: {}", describe_error(&e)));
    let mf020: Vec<_> = report.diagnostics.iter().filter(|d| d.code == "MF020").collect();
    assert_eq!(mf020.len(), 1, "{:?}", report.diagnostics);
    assert_eq!(mf020[0].severity, Severity::Warning);
    assert!(mf020[0].file.as_ref().is_some_and(|f| f.ends_with("x.svg")), "{:?}", mf020[0]);
    assert!(errors(&report.diagnostics).is_empty(), "{:?}", report.diagnostics);
    let ttf = read_artifact(&report, Format::Ttf);
    let t = Sfnt::parse(&ttf);
    for c in ['H', 'E', 'L'] {
        assert!(t.gid(c).is_some_and(|g| t.bounds(g).is_some()), "{c} must be in the font");
    }
    assert!(t.gid_by_name("x").is_none(), "the broken file must not become a glyph");

    // --strict promotes the warning to a failure.
    let mut strict = project.config("dist-strict");
    strict.strict = true;
    match myfonty_core::build(&strict, &myfonty_core::NullSink) {
        Err(Error::Diagnostics(d)) => assert!(d.iter().any(|d| d.code == "MF020"), "{d:?}"),
        other => panic!("--strict must fail on the MF020 warning: {other:?}"),
    }
}

#[test]
fn recursive_import_finds_nested_folders() {
    let project = Project::empty();
    fixtures::write_chars(&project.input, &['H'], Layout::Tight);
    let nested = project.input.join("lower/more");
    fixtures::write_chars(&nested, &['x'], Layout::Tight);
    let mut cfg = project.config("flat");
    let flat = build(&cfg);
    assert!(Sfnt::parse(&read_artifact(&flat, Format::Ttf)).gid('x').is_none());
    cfg.input.recursive = true;
    cfg.output.dir = project.tmp.path().join("rec");
    let rec = build(&cfg);
    assert!(Sfnt::parse(&read_artifact(&rec, Format::Ttf)).gid('x').is_some());
}

#[test]
fn config_file_roundtrip_through_load_config() {
    let project = Project::empty();
    fixtures::write_alphabet(&project.input, Layout::Tight);
    let toml_path = project.tmp.path().join("myfonty.toml");
    std::fs::write(
        &toml_path,
        r#"
[input]
dir = "svg"
[names]
family = "From Toml"
[style]
weight = 700
[output]
dir = "out"
formats = ["ttf"]
timestamp = 1700000000
"#,
    )
    .unwrap();
    let cfg = myfonty_core::load_config(&toml_path).expect("load_config");
    assert_eq!(cfg.input.dir, project.tmp.path().join("svg"), "relative paths resolve against the config file");
    assert_eq!(cfg.output.dir, project.tmp.path().join("out"));
    let report = build(&cfg);
    assert_eq!(report.subfamily, "Bold");
    let ttf = read_artifact(&report, Format::Ttf);
    let f = Sfnt::parse(&ttf);
    assert_eq!(f.family_name().as_deref(), Some("From Toml"));
    use skrifa::raw::TableProvider;
    assert_eq!(f.font.os2().unwrap().us_weight_class(), 700);
}

#[test]
fn unknown_config_keys_are_rejected() {
    let project = Project::empty();
    let p = project.tmp.path().join("myfonty.toml");
    std::fs::write(&p, "[names]\nfamliy = \"typo\"\n").unwrap();
    assert!(matches!(myfonty_core::load_config(&p), Err(Error::Config(_))));
}

// ---------------------------------------------------------------------------------------------
// Progress reporting
// ---------------------------------------------------------------------------------------------

#[test]
fn progress_events_cover_the_pipeline_in_order() {
    use std::sync::Mutex;
    let (project, _) = Project::alphabet(Layout::Tight);
    let events = Mutex::new(Vec::new());
    let sink = |e: myfonty_core::ProgressEvent| events.lock().unwrap().push(e);
    myfonty_core::build(&project.config("dist"), &sink).expect("build");
    let events = events.into_inner().unwrap();
    let stages: Vec<_> = events.iter().map(|e| e.stage).collect();
    for s in
        [myfonty_core::Stage::Import, myfonty_core::Stage::Build, myfonty_core::Stage::Write, myfonty_core::Stage::Done]
    {
        assert!(stages.contains(&s), "missing stage {s:?}");
    }
    assert_eq!(stages.last(), Some(&myfonty_core::Stage::Done));
}
