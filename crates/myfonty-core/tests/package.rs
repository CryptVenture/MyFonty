//! The distribution package: layout, licences, checksums, reproducibility, safety (docs/PACKAGING.md).

use std::io::Read;
use std::path::Path;

use flate2::read::DeflateDecoder;
use myfonty_core::{BuildReport, Config, Error, Format, LicenseChoice, NullSink, Severity, build, package_existing};

/// `(name, bytes, unix mode)` of every entry, CRC-checked, in archive order.
fn read_zip(z: &[u8]) -> Vec<(String, Vec<u8>, u32)> {
    let u16at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]) as usize;
    let u32at = |i: usize| u32::from_le_bytes([z[i], z[i + 1], z[i + 2], z[i + 3]]) as usize;
    let eocd = z.len() - 22;
    assert_eq!(u32at(eocd), 0x0605_4b50);
    let (n, mut at) = (u16at(eocd + 10), u32at(eocd + 16));
    let mut out = Vec::new();
    for _ in 0..n {
        let (method, crc, csize) = (u16at(at + 10), u32at(at + 16), u32at(at + 20));
        let (nl, el, cl) = (u16at(at + 28), u16at(at + 30), u16at(at + 32));
        assert_eq!((el, cl), (0, 0), "no extra fields or comments");
        let off = u32at(at + 42);
        let name = String::from_utf8(z[at + 46..at + 46 + nl].to_vec()).unwrap();
        let raw = &z[off + 30 + nl..off + 30 + nl + csize];
        let mut data = Vec::new();
        if method == 8 {
            DeflateDecoder::new(raw).read_to_end(&mut data).unwrap();
        } else {
            data = raw.to_vec();
        }
        let mut c = flate2::Crc::new();
        c.update(&data);
        assert_eq!(c.sum() as usize, crc, "{name}");
        out.push((name, data, (u32at(at + 38) >> 16) as u32));
        at += 46 + nl;
    }
    out
}

struct Proj {
    _t: tempfile::TempDir,
    cfg: Config,
}

fn proj(f: impl FnOnce(&mut Config)) -> Proj {
    let t = tempfile::tempdir().unwrap();
    let input = t.path().join("in");
    std::fs::create_dir(&input).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="50"/></svg>"#;
    for n in ["O.svg", "H.svg"] {
        std::fs::write(input.join(n), svg).unwrap();
    }
    let mut c = Config::default();
    c.input.dir = input;
    c.output.dir = t.path().join("dist");
    c.output.timestamp = Some(1_700_000_000);
    c.output.formats = Format::ALL.into_iter().collect();
    c.names.family = "Pack Test".into();
    c.names.copyright = "Copyright (c) 2026 Ada Lovelace".into();
    c.names.license = "SIL Open Font License, Version 1.1".into();
    c.names.license_url = "https://openfontlicense.org".into();
    c.package.enabled = true;
    f(&mut c);
    Proj { _t: t, cfg: c }
}

fn zip_of(cfg: &Config, rep: &BuildReport) -> Vec<(String, Vec<u8>, u32)> {
    let a = rep.artifacts.last().unwrap();
    assert!(a.file_name.ends_with(".zip") && a.format.is_none() && a.sha256.is_some());
    let bytes = std::fs::read(cfg.output.dir.join(&a.file_name)).unwrap();
    assert_eq!(a.size as usize, bytes.len());
    read_zip(&bytes)
}

fn get<'a>(z: &'a [(String, Vec<u8>, u32)], name: &str) -> &'a [u8] {
    &z.iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("{name} missing")).1
}

fn text(z: &[(String, Vec<u8>, u32)], name: &str) -> String {
    String::from_utf8(get(z, name).to_vec()).unwrap()
}

#[test]
fn layout_checksums_and_links() {
    let p = proj(|_| {});
    let rep = build(&p.cfg, &NullSink).unwrap();
    let z = zip_of(&p.cfg, &rep);
    let names: Vec<&str> = z.iter().map(|e| e.0.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    assert_eq!(names, sorted, "entries are sorted");
    let root = "Pack-Test-1.000";
    let want: Vec<String> = [
        "",
        "CHECKSUMS.sha256",
        "LICENSE.txt",
        "OFL.txt",
        "README.txt",
        "fonts/",
        "fonts/PackTest-Regular.otf",
        "fonts/PackTest-Regular.ttf",
        "myfonty.json",
        "web/",
        "web/PackTest-Regular-specimen.html",
        "web/PackTest-Regular.css",
        "web/PackTest-Regular.eot",
        "web/PackTest-Regular.otf",
        "web/PackTest-Regular.svg",
        "web/PackTest-Regular.ttf",
        "web/PackTest-Regular.woff",
        "web/PackTest-Regular.woff2",
    ]
    .iter()
    .map(|n| if n.is_empty() { format!("{root}/") } else { format!("{root}/{n}") })
    .collect();
    assert_eq!(names, want);
    assert!(names.iter().all(|n| !n.starts_with('/') && !n.contains("..") && !n.contains('\\') && !n.contains(".zip")));
    for e in &z {
        assert_eq!(e.2, if e.0.ends_with('/') { 0o040_755 } else { 0o100_644 }, "{}", e.0);
    }
    // CHECKSUMS verify every other file (sha256sum -c format) and list nothing else.
    let sums = text(&z, &format!("{root}/CHECKSUMS.sha256"));
    let mut seen = 0;
    for l in sums.lines() {
        let (h, path) = l.split_once("  ").unwrap();
        assert_eq!(h, myfonty_web::sha256_hex(get(&z, &format!("{root}/{path}"))), "{path}");
        seen += 1;
    }
    assert_eq!(seen, z.iter().filter(|e| !e.0.ends_with('/') && !e.0.ends_with("CHECKSUMS.sha256")).count());
    // The stylesheet's links resolve inside web/.
    let css = text(&z, &format!("{root}/web/PackTest-Regular.css"));
    let mut links = 0;
    for part in css.split("url(\"").skip(1) {
        let url = part.split('"').next().unwrap().split(['?', '#']).next().unwrap();
        assert!(names.contains(&format!("{root}/web/{url}").as_str()), "{url}");
        links += 1;
    }
    assert!(links >= 6);
    assert!(rep.diagnostics.iter().any(|d| d.code == "MF120"));
    // a font in the package is the font of the build
    assert_eq!(
        get(&z, &format!("{root}/fonts/PackTest-Regular.ttf")),
        std::fs::read(p.cfg.output.dir.join("PackTest-Regular.ttf")).unwrap()
    );
}

#[test]
fn readme_and_ofl_text() {
    let p = proj(|_| {});
    let rep = build(&p.cfg, &NullSink).unwrap();
    let z = zip_of(&p.cfg, &rep);
    let readme = text(&z, "Pack-Test-1.000/README.txt");
    for needle in [
        "Pack Test 1.000",
        "Copyright (c) 2026 Ada Lovelace",
        "SIL Open Font License",
        "https://openfontlicense.org",
        "macOS",
        "Windows",
        "Linux",
        "@font-face",
        "MyFonty ",
        "2023-11-14",
        "TTF, WOFF",
    ] {
        assert!(readme.contains(needle), "{needle}\n{readme}");
    }
    let lic = text(&z, "Pack-Test-1.000/LICENSE.txt");
    assert!(lic.starts_with("Copyright (c) 2026 Ada Lovelace\n\nThis Font Software is licensed under the SIL Open Font License, Version 1.1."));
    assert_eq!(lic, text(&z, "Pack-Test-1.000/OFL.txt"));
    assert!(!rep.diagnostics.iter().any(|d| d.severity == Severity::Warning && d.code.starts_with("MF12")));
}

#[test]
fn licence_choices() {
    let sha = |s: &[u8]| myfonty_web::sha256_hex(s);
    for (choice, name, head) in [
        (LicenseChoice::Apache2, "apache", "Apache License"),
        (LicenseChoice::Mit, "mit", "MIT License\n\nCopyright (c) 2026 Ada Lovelace"),
        (LicenseChoice::Cc0, "cc0", "Creative Commons Legal Code"),
    ] {
        let p = proj(|c| c.package.license = choice);
        let rep = build(&p.cfg, &NullSink).unwrap();
        let z = zip_of(&p.cfg, &rep);
        let lic = text(&z, "Pack-Test-1.000/LICENSE.txt");
        assert!(lic.trim_start().starts_with(head), "{name}");
        assert!(z.iter().all(|e| !e.0.ends_with("OFL.txt")));
        if name == "apache" {
            assert_eq!(sha(lic.as_bytes()), "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30");
        }
    }
    let p = proj(|c| c.package.license = LicenseChoice::None);
    let z = zip_of(&p.cfg, &build(&p.cfg, &NullSink).unwrap());
    assert!(z.iter().all(|e| !e.0.contains("LICENSE")));
    assert!(text(&z, "Pack-Test-1.000/README.txt").contains("no licence file"));
}

#[test]
fn auto_without_a_licence_warns_and_strict_fails_before_writing() {
    let p = proj(|c| {
        c.names.license.clear();
        c.names.license_url.clear();
    });
    let rep = build(&p.cfg, &NullSink).unwrap();
    assert!(rep.diagnostics.iter().any(|d| d.code == "MF121" && d.severity == Severity::Warning));
    assert!(zip_of(&p.cfg, &rep).iter().all(|e| !e.0.contains("LICENSE")));
    // ignore silences it
    let q = proj(|c| {
        c.names.license.clear();
        c.names.license_url.clear();
        c.ignore = vec!["MF121".into()];
    });
    assert!(!build(&q.cfg, &NullSink).unwrap().diagnostics.iter().any(|d| d.code == "MF121"));
    // strict fails before anything is written
    let s = proj(|c| {
        c.names.license.clear();
        c.names.license_url.clear();
        c.strict = true;
        c.ignore = vec!["MF052".into(), "MF050".into(), "MF053".into(), "MF055".into()];
    });
    assert!(matches!(build(&s.cfg, &NullSink), Err(Error::Diagnostics(_))));
    assert!(!s.cfg.output.dir.exists());
}

#[test]
fn placeholder_copyright_and_name_table_hint() {
    let p = proj(|c| {
        c.names.copyright.clear();
        c.names.license.clear();
        c.package.license = LicenseChoice::Ofl;
    });
    let rep = build(&p.cfg, &NullSink).unwrap();
    let z = zip_of(&p.cfg, &rep);
    assert!(text(&z, "Pack-Test-1.000/LICENSE.txt").starts_with("Copyright (c) <dates>, <Copyright Holder>"));
    let code = |c: &str| rep.diagnostics.iter().find(|d| d.code == c).map(|d| d.severity);
    assert_eq!(code("MF122"), Some(Severity::Warning));
    assert_eq!(code("MF123"), Some(Severity::Info));
}

#[test]
fn license_file_extras_and_name() {
    let t = tempfile::tempdir().unwrap();
    let lic = t.path().join("my-terms.txt");
    let extra = t.path().join("FONTLOG.txt");
    std::fs::write(&lic, "My own terms.\n").unwrap();
    std::fs::write(&extra, "Fontlog\n").unwrap();
    let p = proj(|c| {
        c.package.license_file = Some(lic.clone());
        c.package.extra = vec![extra.clone()];
        c.package.name = Some("Release One.zip".into());
    });
    let z = zip_of(&p.cfg, &build(&p.cfg, &NullSink).unwrap());
    assert!(p.cfg.output.dir.join("Release One.zip").is_file());
    assert_eq!(text(&z, "Release One/LICENSE.txt"), "My own terms.\n");
    assert_eq!(text(&z, "Release One/FONTLOG.txt"), "Fontlog\n");
    assert!(z.iter().all(|e| !e.0.ends_with("OFL.txt")));
    assert!(text(&z, "Release One/CHECKSUMS.sha256").contains("  FONTLOG.txt\n"));
}

#[test]
fn config_validation() {
    let t = tempfile::tempdir().unwrap();
    let big = t.path().join("big.bin");
    std::fs::write(&big, vec![0u8; 5 * 1024 * 1024 + 1]).unwrap();
    let ok = t.path().join("a.txt");
    std::fs::write(&ok, "x").unwrap();
    type Edit = Box<dyn Fn(&mut Config)>;
    let cases: Vec<Edit> = vec![
        Box::new(|c| c.package.name = Some("../x".into())),
        Box::new(|c| c.package.name = Some("a/b".into())),
        Box::new(|c| c.package.name = Some(".hidden".into())),
        Box::new(|c| c.package.license_file = Some("/definitely/missing.txt".into())),
        Box::new({
            let t = t.path().to_path_buf();
            move |c| c.package.license_file = Some(t.clone())
        }),
        Box::new({
            let b = big.clone();
            move |c| c.package.extra = vec![b.clone()]
        }),
        Box::new({
            let o = ok.clone();
            move |c| c.package.extra = vec![o.clone(); 2]
        }),
        Box::new({
            let o = ok.clone();
            move |c| c.package.extra = vec![o.clone(); 21]
        }),
        Box::new({
            let r = t.path().join("README.txt");
            std::fs::write(&r, "x").unwrap();
            move |c| c.package.extra = vec![r.clone()]
        }),
    ];
    for (i, f) in cases.iter().enumerate() {
        let p = proj(|c| f(c));
        assert!(matches!(build(&p.cfg, &NullSink), Err(Error::Config(_))), "case {i}");
        assert!(!p.cfg.output.dir.exists(), "case {i} wrote files");
    }
}

#[test]
fn reproducible_and_repackageable_without_a_rebuild() {
    let p = proj(|_| {});
    let rep = build(&p.cfg, &NullSink).unwrap();
    let zip = p.cfg.output.dir.join(&rep.artifacts.last().unwrap().file_name);
    let first = std::fs::read(&zip).unwrap();
    // a second build in another folder (same timestamp) gives the same bytes
    let mut other = p.cfg.clone();
    other.output.dir = p.cfg.output.dir.with_file_name("dist2");
    build(&other, &NullSink).unwrap();
    assert_eq!(first, std::fs::read(other.output.dir.join(zip.file_name().unwrap())).unwrap());
    // re-packaging the existing output (which now contains the zip) gives the same bytes again
    let again = package_existing(&p.cfg).unwrap();
    let second = std::fs::read(&zip).unwrap();
    for (a, b) in read_zip(&first).iter().zip(read_zip(&second).iter()) {
        assert_eq!(a.0, b.0);
        assert_eq!(
            String::from_utf8_lossy(&a.1).chars().take(3000).collect::<String>(),
            String::from_utf8_lossy(&b.1).chars().take(3000).collect::<String>(),
            "{}",
            a.0
        );
    }
    assert_eq!(first, second);
    assert_eq!(again.artifacts.iter().filter(|a| a.file_name.ends_with(".zip")).count(), 1);
    assert!(!read_zip(&first).iter().any(|e| e.0.ends_with(".zip")), "the zip never contains itself");
    // another timestamp changes the entry times, not the content
    let mut later = p.cfg.clone();
    later.output.timestamp = Some(1_800_000_000);
    later.output.dir = p.cfg.output.dir.with_file_name("dist3");
    build(&later, &NullSink).unwrap();
    assert_ne!(first, std::fs::read(later.output.dir.join(zip.file_name().unwrap())).unwrap());
}

#[test]
fn a_failed_repackage_keeps_the_previous_zip_and_changed_files_are_refused() {
    let t = tempfile::tempdir().unwrap();
    let extra = t.path().join("NOTES.txt");
    std::fs::write(&extra, "n").unwrap();
    let p = proj(|c| c.package.extra = vec![extra.clone()]);
    let rep = build(&p.cfg, &NullSink).unwrap();
    let zip = p.cfg.output.dir.join(&rep.artifacts.last().unwrap().file_name);
    let before = std::fs::read(&zip).unwrap();
    std::fs::remove_file(&extra).unwrap();
    assert!(package_existing(&p.cfg).is_err());
    assert_eq!(before, std::fs::read(&zip).unwrap());
    let leftovers: Vec<_> = std::fs::read_dir(&p.cfg.output.dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
    // a font changed after the build is not silently packaged
    let mut c2 = p.cfg.clone();
    c2.package.extra.clear();
    std::fs::write(p.cfg.output.dir.join("PackTest-Regular.ttf"), b"changed").unwrap();
    match package_existing(&c2) {
        Err(Error::Diagnostics(d)) => assert_eq!(d[0].code, "MF124"),
        other => panic!("{other:?}"),
    }
    assert!(Path::new(&zip).is_file());
}

#[test]
fn url_prefix_is_removed_from_the_packaged_stylesheet() {
    let p = proj(|c| c.web.url_prefix = "/fonts/".into());
    let rep = build(&p.cfg, &NullSink).unwrap();
    let on_disk = std::fs::read_to_string(p.cfg.output.dir.join("PackTest-Regular.css")).unwrap();
    assert!(on_disk.contains("url(\"/fonts/"));
    let z = zip_of(&p.cfg, &rep);
    let css = text(&z, "Pack-Test-1.000/web/PackTest-Regular.css");
    assert!(!css.contains("/fonts/") && css.contains("url(\"PackTest-Regular.woff2\")"));
    assert!(rep.diagnostics.iter().any(|d| d.code == "MF125"));
}
