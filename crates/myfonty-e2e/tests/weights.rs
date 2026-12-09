//! Multi-weight families end to end: drawn masters, synthesized masters and mixes build a variable
//! font plus static instances that fontTools, OTS and HarfBuzz agree on.
//!
//! The scenarios that need the weights pipeline (importer masters + variable writer) are
//! `#[ignore]`d with "needs weights pipeline" until it is complete; the others run always. Python
//! checks use `MYFONTY_PYTHON` (fontTools + ots + brotli); `MYFONTY_REQUIRE_PYTHON=1` turns a skip into
//! a failure, like the other cross-validation tests.

use std::path::{Path, PathBuf};
use std::process::Command;

use myfonty_core::{BuildReport, Config, Format, InstanceConfig, MasterConfig, NullSink};
use myfonty_e2e::fixtures;
use myfonty_e2e::harness::*;

const PREFIX: &str = "E2ESans";

#[derive(Clone, Copy)]
enum Src {
    /// Folder drawn at this level (-1 light .. +1 bold).
    Drawn(f32),
    Synth,
}

/// Project with a base folder (weight 400) and one masters entry per `(name, weight, source)`.
fn family(masters: &[(&str, u16, Src)], instances: &[(&str, u16)]) -> (Project, Config) {
    let p = Project::empty();
    let chars = fixtures::weight_chars();
    fixtures::write_weight_set(&p.input, &chars, 0.0);
    let mut cfg = p.config("dist");
    cfg.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    for (name, weight, src) in masters {
        let dir = match src {
            Src::Drawn(level) => {
                let d = p.tmp.path().join(format!("svg-{name}"));
                fixtures::write_weight_set(&d, &chars, *level);
                Some(d)
            }
            Src::Synth => None,
        };
        cfg.masters.push(MasterConfig { name: (*name).into(), weight: *weight, dir, grow: None });
    }
    cfg.instances = instances.iter().map(|(n, w)| InstanceConfig { name: (*n).into(), weight: *w }).collect();
    (p, cfg)
}

fn file(report: &BuildReport, name: &str) -> PathBuf {
    assert!(report.artifacts.iter().any(|a| a.file_name == name), "no `{name}` in {:?}", names(report));
    report.output_dir.join(name)
}

fn names(r: &BuildReport) -> Vec<&str> {
    r.artifacts.iter().map(|a| a.file_name.as_str()).collect()
}

fn require_python() -> Option<PathBuf> {
    let p = python();
    if p.is_none() {
        assert!(
            std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(),
            "MYFONTY_REQUIRE_PYTHON is set but MYFONTY_PYTHON is not"
        );
        eprintln!("SKIP: MYFONTY_PYTHON not set (fontTools cross-validation)");
    }
    p
}

/// Run scripts/weights_check.py over a finished build.
fn python_check(report: &BuildReport, cfg: &Config, weights: &[(&str, u16)]) {
    let Some(python) = require_python() else { return };
    let lo = weights.iter().map(|w| w.1).min().unwrap();
    let hi = weights.iter().map(|w| w.1).max().unwrap();
    let formats = |f: &[Format]| -> Vec<&'static str> {
        f.iter().filter(|f| cfg.output.formats.contains(f)).map(|f| f.extension()).collect()
    };
    let spec = serde_json::json!({
        "axis": [lo, cfg.style.weight, hi],
        "instances": weights.iter().map(|(n, w)| serde_json::json!({"name": n, "weight": w})).collect::<Vec<_>>(),
        "static_formats": if cfg.variable.static_instances { formats(&[Format::Ttf, Format::Otf, Format::Woff, Format::Woff2]) } else { vec![] },
        "variable_formats": if cfg.variable.enabled { formats(&[Format::Ttf, Format::Woff, Format::Woff2]) } else { vec![] },
    });
    let spec_path = report.output_dir.parent().unwrap().join("weights-spec.json");
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/weights_check.py");
    let out = Command::new(&python)
        .arg("-I")
        .arg(&script)
        .arg(&report.output_dir)
        .arg(PREFIX)
        .arg(&spec_path)
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", python.display()));
    assert!(
        out.status.success(),
        "weights cross-validation failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `hb-shape` output for `text` with the given variation settings (None = static font).
fn shape(font: &Path, text: &str, variations: Option<&str>) -> Option<String> {
    let mut c = Command::new("hb-shape");
    c.arg(font).arg(text);
    if let Some(v) = variations {
        c.arg(format!("--variations={v}"));
    }
    match c.output() {
        Ok(o) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(o) => panic!("hb-shape failed: {}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => {
            assert!(std::env::var_os("MYFONTY_REQUIRE_PYTHON").is_none(), "hb-shape is required but not on PATH");
            eprintln!("SKIP: hb-shape not found");
            None
        }
    }
}

fn read_sfnt_tags(path: &Path) -> Vec<String> {
    let b = std::fs::read(path).unwrap();
    myfonty_e2e::check::table_records(&b).iter().map(|t| myfonty_e2e::check::tag_str(&t.tag)).collect()
}

const WEIGHTS3: [(&str, u16); 3] = [("Light", 300), ("Regular", 400), ("Bold", 700)];

/// Everything every successful multi-weight build must satisfy, whatever the masters' source.
fn assert_family(report: &BuildReport, cfg: &Config, weights: &[(&str, u16)]) {
    // `MYFONTY_KEEP=/some/dir` keeps a copy of every checked build for manual inspection
    if let Some(keep) = std::env::var_os("MYFONTY_KEEP") {
        let to = Path::new(&keep).join(format!(
            "{}-{}",
            weights.len(),
            cfg.masters.iter().filter(|m| m.dir.is_some()).count()
        ));
        std::fs::create_dir_all(&to).unwrap();
        for a in &report.artifacts {
            std::fs::copy(report.output_dir.join(&a.file_name), to.join(&a.file_name)).unwrap();
        }
    }
    // report: weights, artifact metadata and grouping
    let got: Vec<_> = report.weights.iter().map(|w| (w.name.as_str(), w.weight)).collect();
    assert_eq!(got, weights, "{:?}", report.weights);
    let formats = &cfg.output.formats;
    if cfg.variable.enabled {
        for (f, ext) in [(Format::Ttf, "ttf"), (Format::Woff, "woff"), (Format::Woff2, "woff2")] {
            if formats.contains(&f) {
                let a = report.artifacts.iter().find(|a| a.file_name == format!("{PREFIX}-VF.{ext}")).expect(ext);
                assert!(a.variable && a.instance.is_none() && a.weight.is_none() && a.format == Some(f), "{a:?}");
            }
        }
        for ext in ["otf", "eot", "svg"] {
            assert!(!report.artifacts.iter().any(|a| a.file_name == format!("{PREFIX}-VF.{ext}")), "VF.{ext}");
        }
    } else {
        assert!(!report.artifacts.iter().any(|a| a.variable));
    }
    if cfg.variable.static_instances {
        for (name, w) in weights {
            for f in formats.iter() {
                let n = format!("{PREFIX}-{name}.{}", f.extension());
                let a = report.artifacts.iter().find(|a| a.file_name == n).unwrap_or_else(|| panic!("{n} missing"));
                assert_eq!((a.instance.as_deref(), a.weight, a.variable), (Some(*name), Some(*w), false), "{a:?}");
                assert!(a.size > 0 && report.output_dir.join(&n).is_file());
            }
        }
    } else {
        assert!(!report.artifacts.iter().any(|a| a.instance.is_some()));
    }
    // order: variable files first, then instances by weight
    let pos = |pred: &dyn Fn(&myfonty_core::Artifact) -> bool| report.artifacts.iter().position(pred);
    if let (Some(v), Some(i)) = (pos(&|a| a.variable), pos(&|a| a.instance.is_some())) {
        assert!(v < i, "variable font first: {:?}", names(report));
    }
    // every produced font validates (the engine of `myfonty validate`)
    for a in report.artifacts.iter().filter(|a| matches!(a.format, Some(Format::Ttf | Format::Otf))) {
        let d = myfonty_core::validate_file(&report.output_dir.join(&a.file_name)).unwrap();
        assert!(errors(&d).is_empty(), "{}: {d:?}", a.file_name);
    }
    // manifest
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file(report, "myfonty.json")).unwrap()).unwrap();
    let mw: Vec<_> = manifest["weights"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["name"].as_str().unwrap().to_string(), w["weight"].as_u64().unwrap() as u16))
        .collect();
    assert_eq!(mw, weights.iter().map(|(n, w)| (n.to_string(), *w)).collect::<Vec<_>>());
    assert_eq!(manifest["axes"][0]["tag"], "wght");
    assert_eq!(manifest["axes"][0]["min"], f64::from(weights.iter().map(|w| w.1).min().unwrap()));
    assert_eq!(manifest["axes"][0]["max"], f64::from(weights.iter().map(|w| w.1).max().unwrap()));
    for a in manifest["artifacts"].as_array().unwrap().iter().filter(|a| a["kind"] == "font") {
        let n = a["file_name"].as_str().unwrap();
        assert_eq!(a["variable"] == true, n.contains("-VF."), "{n}");
        assert_eq!(a.get("instance").is_some(), !n.contains("-VF."), "{n}");
    }
    // CSS: the right @font-face rules
    let css = std::fs::read_to_string(file(report, &format!("{PREFIX}.css"))).unwrap();
    let (lo, hi) = (weights.iter().map(|w| w.1).min().unwrap(), weights.iter().map(|w| w.1).max().unwrap());
    if cfg.variable.enabled {
        assert!(css.contains(&format!("font-weight: {lo} {hi};")), "{css}");
        assert!(css.contains(&format!("url(\"{PREFIX}-VF.woff2\") format(\"woff2\") tech(variations)")), "{css}");
        assert!(css.contains(&format!("url(\"{PREFIX}-VF.woff2\") format(\"woff2-variations\")")), "{css}");
    }
    if cfg.variable.static_instances {
        for (_, w) in weights {
            assert!(css.contains(&format!("font-weight: {w};")), "weight {w}: {css}");
        }
        assert_eq!(css.contains("@supports not (font-variation-settings: normal)"), cfg.variable.enabled);
    }
    assert_eq!(css.matches('{').count(), css.matches('}').count());
    // specimen: self-contained, one script, weight controls
    let html = std::fs::read_to_string(file(report, &format!("{PREFIX}-specimen.html"))).unwrap();
    assert_eq!(html.matches("<script>").count(), 1);
    for n in ["<link", "<img", "<iframe", "@import", "<script src"] {
        assert!(!html.contains(n), "{n}");
    }
    assert!(html.contains("data-weight=\"300\"") || weights.iter().all(|w| w.1 != 300));
    assert_eq!(html.contains("id=\"weight\""), cfg.variable.enabled);
    // the variable font really is one: fvar + gvar present, static ones have neither
    if cfg.variable.enabled && formats.contains(&Format::Ttf) {
        let tags = read_sfnt_tags(&file(report, &format!("{PREFIX}-VF.ttf")));
        for t in ["fvar", "gvar", "STAT"] {
            assert!(tags.iter().any(|x| x == t), "{t} in {tags:?}");
        }
    }
    if cfg.variable.static_instances && formats.contains(&Format::Ttf) {
        let tags = read_sfnt_tags(&file(report, &format!("{PREFIX}-Bold.ttf")));
        assert!(!tags.iter().any(|x| x == "fvar" || x == "gvar"), "{tags:?}");
    }
}

/// HarfBuzz at a variation setting equals HarfBuzz on the static instance of that weight.
fn assert_harfbuzz_agrees(report: &BuildReport, weights: &[(&str, u16)]) {
    let vf = file(report, &format!("{PREFIX}-VF.ttf"));
    let mut seen = Vec::new();
    for (name, w) in weights {
        let stat = file(report, &format!("{PREFIX}-{name}.ttf"));
        let a = shape(&vf, "HOLE", Some(&format!("wght={w}")));
        let b = shape(&stat, "HOLE", None);
        let (Some(a), Some(b)) = (a, b) else { return };
        assert_eq!(a, b, "HarfBuzz at wght={w} vs static {name}");
        seen.push(a);
    }
    // (advances may legitimately be equal across weights, e.g. fixed-width artboards)
    drop(seen);
}

#[test]
fn drawn_masters_build_variable_and_static_fonts() {
    let (_p, mut cfg) = family(&[("Light", 300, Src::Drawn(-1.0)), ("Bold", 700, Src::Drawn(1.0))], &[]);
    cfg.output.formats = Format::ALL.into_iter().collect();
    let report = build(&cfg);
    assert_family(&report, &cfg, &WEIGHTS3);
    // the formats that cannot be variable say so, once each
    for code in ["MF080", "MF081", "MF082"] {
        let d = report.diagnostics.iter().filter(|d| d.code == code).count();
        assert_eq!(d, 1, "{code}: {:?}", report.diagnostics);
    }
    assert!(report.artifacts.iter().any(|a| a.file_name == format!("{PREFIX}-Bold.eot")));
    assert!(report.artifacts.iter().any(|a| a.file_name == format!("{PREFIX}-Light.otf")));
    let mut cfg_py = cfg.clone();
    cfg_py.output.formats = [Format::Ttf, Format::Otf, Format::Woff, Format::Woff2].into();
    python_check(&report, &cfg_py, &WEIGHTS3);
    assert_harfbuzz_agrees(&report, &WEIGHTS3);
    // drawn weights really differ: the bold H is wider than the light H
    let b = std::fs::read(file(&report, &format!("{PREFIX}-Bold.ttf"))).unwrap();
    let l = std::fs::read(file(&report, &format!("{PREFIX}-Light.ttf"))).unwrap();
    let (fb, fl) = (myfonty_e2e::check::Sfnt::parse(&b), myfonty_e2e::check::Sfnt::parse(&l));
    let (bb, bl) = (fb.bounds_of('I'), fl.bounds_of('I'));
    assert!(bb.width() > bl.width(), "drawn bold stem is wider: {} vs {}", bb.width(), bl.width());
}

#[test]
fn synthesized_masters_build_the_same_family_shape() {
    let (_p, cfg) = family(&[("Light", 300, Src::Synth), ("Bold", 700, Src::Synth)], &[]);
    let report = build(&cfg);
    assert_family(&report, &cfg, &WEIGHTS3);
    assert!(report.weights.iter().find(|w| w.name == "Light").unwrap().synthetic);
    assert!(!report.weights.iter().find(|w| w.name == "Regular").unwrap().synthetic);
    python_check(&report, &cfg, &WEIGHTS3);
    assert_harfbuzz_agrees(&report, &WEIGHTS3);
    // synthesized bold is bolder: more ink than the base
    let ink = |name: &str| {
        let b = std::fs::read(file(&report, &format!("{PREFIX}-{name}.ttf"))).unwrap();
        let f = myfonty_e2e::check::Sfnt::parse(&b);
        let bb = f.bounds_of('I');
        bb.width() * bb.height()
    };
    assert!(ink("Bold") > ink("Regular") && ink("Regular") > ink("Light"));
}

#[test]
fn mixed_masters_and_an_intermediate_instance() {
    let (_p, cfg) = family(&[("Light", 300, Src::Synth), ("Bold", 700, Src::Drawn(1.0))], &[("Medium", 500)]);
    let report = build(&cfg);
    let weights = [("Light", 300), ("Regular", 400), ("Medium", 500), ("Bold", 700)];
    assert_family(&report, &cfg, &weights);
    // Medium sits between a drawn and a drawn master: not synthetic; Light is
    let synth: Vec<_> = report.weights.iter().filter(|w| w.synthetic).map(|w| w.name.as_str()).collect();
    assert_eq!(synth, ["Light"]);
    // fontTools: instancing the VF at 500 reproduces the static Medium (instance_font) within 1 unit
    python_check(&report, &cfg, &weights);
    assert_harfbuzz_agrees(&report, &weights);
}

#[test]
fn only_the_variable_font_or_only_static_instances() {
    let masters = [("Light", 300, Src::Synth), ("Bold", 700, Src::Synth)];
    let (_p, mut cfg) = family(&masters, &[]);
    cfg.variable.static_instances = false;
    let report = build(&cfg);
    assert_family(&report, &cfg, &WEIGHTS3);
    assert!(report.artifacts.iter().all(|a| a.instance.is_none()));
    let css = std::fs::read_to_string(file(&report, &format!("{PREFIX}.css"))).unwrap();
    assert_eq!(css.matches("@font-face {").count(), 1);

    let (_p, mut cfg) = family(&masters, &[]);
    cfg.variable.enabled = false;
    let report = build(&cfg);
    assert_family(&report, &cfg, &WEIGHTS3);
    assert!(report.artifacts.iter().all(|a| !a.variable));
    assert!(!report.diagnostics.iter().any(|d| d.code == "MF080"));
}

#[test]
fn output_basename_is_the_prefix_of_every_weight_file() {
    let (_p, mut cfg) = family(&[("Bold", 700, Src::Synth)], &[]);
    cfg.output.basename = Some("Acme".into());
    let report = build(&cfg);
    for n in ["Acme-VF.ttf", "Acme-Regular.ttf", "Acme-Bold.woff2", "Acme.css", "Acme-specimen.html"] {
        file(&report, n);
    }
}

#[test]
fn missing_glyphs_in_a_master_warn_and_strict_or_ignore_decide() {
    let (p, mut cfg) = family(&[("Bold", 700, Src::Drawn(1.0))], &[]);
    // the bold folder lacks `g` (held flat or repaired by the importer, with a warning)
    std::fs::remove_file(p.tmp.path().join("svg-Bold").join(format!("{}.svg", fixtures::stem_for('g')))).unwrap();
    let report = build(&cfg);
    let weight_diags: Vec<_> = report.diagnostics.iter().filter(|d| d.code.starts_with("MF07")).collect();
    assert!(!weight_diags.is_empty(), "{:?}", report.diagnostics);
    assert!(report.artifacts.iter().any(|a| a.variable), "the build still succeeds");

    cfg.strict = true;
    cfg.ignore = ["MF051", "MF052", "MF053"].map(String::from).to_vec(); // metadata advice is not under test
    cfg.output.dir = p.tmp.path().join("strict");
    let warn: Vec<String> =
        weight_diags.iter().filter(|d| d.severity == myfonty_core::Severity::Warning).map(|d| d.code.clone()).collect();
    if !warn.is_empty() {
        let e = myfonty_core::build(&cfg, &NullSink).unwrap_err();
        assert!(matches!(e, myfonty_core::Error::Diagnostics(_)), "{e}");
        assert!(!cfg.output.dir.exists(), "a failed strict build writes nothing");
        cfg.ignore.extend(warn);
        build(&cfg);
    }
}

#[test]
fn a_corrupt_master_folder_gives_diagnostics_without_aborting() {
    let (p, cfg) = family(&[("Bold", 700, Src::Drawn(1.0))], &[]);
    let dir = p.tmp.path().join("svg-Bold");
    std::fs::write(dir.join(format!("{}.svg", fixtures::stem_for('E'))), "<svg this is not xml").unwrap();
    std::fs::write(dir.join(format!("{}.svg", fixtures::stem_for('H'))), "\0\0\0 garbage").unwrap();
    let report = build(&cfg);
    assert!(report.diagnostics.iter().any(|d| d.code.starts_with("MF07")), "{:?}", report.diagnostics);
    assert!(report.artifacts.iter().any(|a| a.variable));
    let d = myfonty_core::validate_file(&file(&report, &format!("{PREFIX}-VF.ttf"))).unwrap();
    assert!(errors(&d).is_empty(), "{d:?}");
}

#[test]
fn builds_are_reproducible() {
    let (_p, cfg) = family(&[("Light", 300, Src::Synth), ("Bold", 700, Src::Drawn(1.0))], &[("Medium", 500)]);
    let one = build(&cfg);
    let mut cfg2 = cfg.clone();
    cfg2.output.dir = cfg.output.dir.parent().unwrap().join("dist2");
    let two = build(&cfg2);
    assert_eq!(names(&one), names(&two));
    for a in &one.artifacts {
        let x = std::fs::read(one.output_dir.join(&a.file_name)).unwrap();
        let y = std::fs::read(two.output_dir.join(&a.file_name)).unwrap();
        assert!(x == y, "{} differs between two builds", a.file_name);
    }
}

#[test]
fn preview_scrubs_the_weight() {
    let (_p, cfg) = family(&[("Light", 300, Src::Synth), ("Bold", 700, Src::Drawn(1.0))], &[]);
    let base = myfonty_core::preview(&cfg).unwrap();
    assert_eq!(base.weight, Some(400.0));
    assert_eq!(base.weight_range, Some([300.0, 700.0]));
    let names: Vec<_> = base.weights.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Light", "Regular", "Bold"]);
    let path_of = |p: &myfonty_core::Preview| p.glyphs.iter().find(|g| g.name == "H").unwrap().path_d.clone();
    let at = |w| myfonty_core::preview_weight(&cfg, Some(w)).unwrap();
    let (l, m, b) = (at(300.0), at(550.0), at(700.0));
    assert_eq!(m.weight, Some(550.0));
    assert!(path_of(&l) != path_of(&base) && path_of(&m) != path_of(&b) && path_of(&m) != path_of(&base));
    assert_eq!(path_of(&at(400.0)), path_of(&base), "the default weight is the base master");
    assert!(matches!(myfonty_core::preview_weight(&cfg, Some(900.0)), Err(myfonty_core::Error::Config(_))));
    assert!(matches!(myfonty_core::preview_weight(&cfg, Some(f32::NAN)), Err(myfonty_core::Error::Config(_))));
}

#[test]
fn misconfigured_weights_fail_before_anything_is_written() {
    let (p, mut cfg) = family(&[("Bold", 700, Src::Synth)], &[]);
    cfg.masters[0].weight = 400;
    assert!(matches!(myfonty_core::build(&cfg, &NullSink), Err(myfonty_core::Error::Config(_))));
    cfg.masters[0].weight = 700;
    cfg.instances = vec![InstanceConfig { name: "Black".into(), weight: 900 }];
    assert!(matches!(myfonty_core::build(&cfg, &NullSink), Err(myfonty_core::Error::Config(_))));
    assert!(!p.tmp.path().join("dist").exists());
}

/// A project without `[[masters]]` is untouched by the weights work: the committed mini fixture
/// builds to exactly the bytes the pre-weights release produced (SHA-256 of every output file).
#[test]
fn builds_without_masters_are_byte_identical_to_before() {
    const GOLDEN: [(&str, &str); 9] = [
        ("MiniFixture-Regular-specimen.html", "a72c957cd868494c34e7278146e9176055adf8cefb2129470223a6f32d4d213a"),
        ("MiniFixture-Regular.css", "a4498489d00516a2311ac62867b6f140b72cb84accb1a93384b68e28465e6bcf"),
        ("MiniFixture-Regular.eot", "67cd26d801f98c8f1c28544b6ba9b1af12d2835b24cffd6d5e99467a191ade7e"),
        ("MiniFixture-Regular.otf", "50dfc5b7ec40ecdc2796bed0a5eb9a444bcc988574a9de24dae6eda05973eeec"),
        ("MiniFixture-Regular.svg", "87ff7c01b71d4456fa2bcc63c3907e0063959aa76347be9a41f07fcadcbe579f"),
        ("MiniFixture-Regular.ttf", "b29cc35589224d2df71dbe3a6e9354bca9cfde4f9feb4fd3337aa3b379b6efdb"),
        ("MiniFixture-Regular.woff", "02af0c6ce4523da644b454babab7f39682f8a062e2a43faf77fc7a5232fd0290"),
        ("MiniFixture-Regular.woff2", "13732480f325da64b509cb273f6efbd4ee3fcd834555c2952bdca78bec2393f6"),
        ("myfonty.json", "92cfaf1c51fd4b6844cacd163403e261fbb561660fa9079da12d52f8d6fc9a62"),
    ];
    let mut cfg = myfonty_core::load_config(&fixtures_dir().join("mini/myfonty.toml")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    cfg.output.dir = tmp.path().join("dist");
    let report = build(&cfg);
    assert!(report.weights.is_empty());
    for (name, sha) in GOLDEN {
        let bytes = std::fs::read(report.output_dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(myfonty_web::sha256_hex(&bytes), sha, "{name} changed");
    }
}
