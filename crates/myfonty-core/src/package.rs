//! The distribution package: one reproducible zip with every built file, the licence, a README and
//! checksums (docs/PACKAGING.md). Layout inside the zip, under one top-level folder `<name>/`:
//! `fonts/` (TTF, OTF), `web/` (WOFF, WOFF2, EOT, SVG font, CSS, specimen, and a copy of every
//! TTF/OTF the CSS links to, so `web/` can be uploaded on its own), `LICENSE.txt` (+ `OFL.txt`),
//! `README.txt`, `CHECKSUMS.sha256`, `myfonty.json` and the `package.extra` files.
//!
//! MF120 packaged (info) - MF121 no licence file (warning) - MF122 copyright placeholder written
//! (warning) - MF123 licence fields of the font empty (info) - MF124 a file to package is missing,
//! unreadable or changed since the build (error) - MF125 stylesheet links (info / warning).

use std::collections::BTreeSet;
use std::path::Path;

use myfonty_model::{Artifact, Config, Diagnostic, Error, Format, LicenseChoice, Result, Severity};

use crate::{BuildReport, WeightSummary};

use crate::licenses::{self, Resolved};
use crate::zipwriter::{DosTime, File, Method, write_zip};

pub const MF120: &str = "MF120";
pub const MF121: &str = "MF121";
pub const MF122: &str = "MF122";
pub const MF123: &str = "MF123";
pub const MF124: &str = "MF124";
pub const MF125: &str = "MF125";

/// Largest `package.license_file` / `package.extra` file.
pub const MAX_EXTRA_BYTES: u64 = 5 * 1024 * 1024;
/// Most `package.extra` files.
pub const MAX_EXTRAS: usize = 20;
/// Names the package writes itself; an extra file may not use them.
const RESERVED: [&str; 5] = ["LICENSE.txt", "OFL.txt", "README.txt", "CHECKSUMS.sha256", "myfonty.json"];

/// The zip and the diagnostics of writing it.
#[derive(Debug, Clone)]
pub struct Packaged {
    pub artifact: Artifact,
    pub diagnostics: Vec<Diagnostic>,
}

/// Everything read and decided before the build: licence text, extra files.
pub(crate) struct Prepared {
    license: Resolved,
    /// `package.license_file` bytes (wins over the catalog).
    license_file: Option<Vec<u8>>,
    extras: Vec<(String, Vec<u8>)>,
}

fn name_is_safe(n: &str) -> bool {
    !n.is_empty()
        && n != "."
        && !n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !n.contains("..")
        && !n.chars().any(char::is_control)
}

fn read_limited(p: &Path, what: &str) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(p).map_err(|e| Error::Config(format!("{what} `{}`: {e}", p.display())))?;
    if !meta.is_file() {
        return Err(Error::Config(format!("{what} `{}` is not a regular file", p.display())));
    }
    if meta.len() > MAX_EXTRA_BYTES {
        return Err(Error::Config(format!("{what} `{}` is larger than {} MiB", p.display(), MAX_EXTRA_BYTES >> 20)));
    }
    std::fs::read(p).map_err(|e| Error::io(p, e))
}

/// `package.name` must be a plain file name; a trailing `.zip` is dropped.
fn explicit_name(cfg: &Config) -> Result<Option<String>> {
    let Some(n) = cfg.package.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { return Ok(None) };
    crate::output::validate_basename(Some(n)).map_err(|_| {
        Error::Config(format!(
            "package.name `{}` must be a plain file name (no path separators or `..`)",
            n.escape_debug()
        ))
    })?;
    let n = n.strip_suffix(".zip").or_else(|| n.strip_suffix(".ZIP")).unwrap_or(n);
    if !name_is_safe(n) || n.starts_with('.') {
        return Err(Error::Config(format!(
            "package.name `{}` may not start with a dot or contain : * ? \" < > |",
            n.escape_debug()
        )));
    }
    Ok(Some(n.to_string()))
}

/// `Family-1.000` with everything but letters, digits and `._-` removed (spaces become `-`).
fn default_name(family: &str, version: &str) -> String {
    let clean = |s: &str| {
        let t: String = s
            .trim()
            .chars()
            .map(|c| if c.is_whitespace() { '-' } else { c })
            .filter(|c| c.is_alphanumeric() || "._-".contains(*c))
            .collect();
        t.trim_matches(['-', '.']).to_string()
    };
    let (f, v) = (clean(family), clean(version));
    match (f.is_empty(), v.is_empty()) {
        (true, true) => "MyFont".into(),
        (false, true) => f,
        (true, false) => format!("MyFont-{v}"),
        _ => format!("{f}-{v}"),
    }
}

/// Validate `package.*`, read the licence file and extras, and decide the licence. Diagnostics
/// are the ones known before the build (MF121-MF123).
pub(crate) fn prepare(cfg: &Config) -> Result<(Prepared, Vec<Diagnostic>)> {
    let p = &cfg.package;
    explicit_name(cfg)?;
    if p.extra.len() > MAX_EXTRAS {
        return Err(Error::Config(format!(
            "package.extra lists {} files; at most {MAX_EXTRAS} are allowed",
            p.extra.len()
        )));
    }
    let license_file = p.license_file.as_deref().map(|f| read_limited(f, "package.license_file")).transpose()?;
    let mut extras: Vec<(String, Vec<u8>)> = Vec::new();
    for f in &p.extra {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !name_is_safe(&name) {
            return Err(Error::Config(format!("package.extra `{}` has no usable file name", f.display())));
        }
        let lower = name.to_lowercase();
        if RESERVED.iter().any(|r| r.to_lowercase() == lower) || extras.iter().any(|(n, _)| n.to_lowercase() == lower) {
            return Err(Error::Config(format!(
                "package.extra: two files would both be called `{name}` in the package"
            )));
        }
        extras.push((name, read_limited(f, "package.extra")?));
    }
    let license = licenses::resolve(p.license, &cfg.names);
    let mut d = Vec::new();
    if license_file.is_none() {
        if license.text.is_none() && p.license != LicenseChoice::None {
            d.push(Diagnostic::warning(
                MF121,
                "the package has no licence file: names.license is not a recognised licence and too short to be a licence text. \
                 Choose one in [package] license, or set package.license_file",
            ));
        }
        if license.placeholder {
            d.push(Diagnostic::warning(
                MF122,
                "names.copyright is empty, so the licence file carries a marked placeholder in place of the copyright line; \
                 set names.copyright (for example \"Copyright (c) 2026 Your Name\")",
            ));
        }
        if license.id.is_some() && (cfg.names.license.trim().is_empty() || cfg.names.license_url.trim().is_empty()) {
            d.push(Diagnostic::info(
                MF123,
                format!(
                    "the package carries the {} but names.license / names.license_url are empty, so the font itself does not say so; \
                     choose the licence in the metadata (name table IDs 13 and 14)",
                    license.label
                ),
            ));
        }
    }
    Ok((Prepared { license, license_file, extras }, crate::suppress(cfg, d)))
}

fn zip_stamp(cfg: &Config) -> Option<i64> {
    cfg.output
        .timestamp
        .or_else(|| std::env::var("SOURCE_DATE_EPOCH").ok()?.trim().parse::<i64>().ok().filter(|t| *t >= 0))
}

fn date_of(secs: i64) -> String {
    let t = DosTime::from_unix(secs);
    format!("{:04}-{:02}-{:02}", 1980 + (t.date >> 9), (t.date >> 5) & 15, t.date & 31)
}

fn ext_of(name: &str) -> String {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

// ---- stylesheet links ----------------------------------------------------------------------------------

/// `(start, end, value)` of every non-`data:` `url(...)` in `text`; `value` is unescaped.
fn css_urls(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("url(") {
        let mut s = at + i + 4;
        let b = text.as_bytes();
        while s < b.len() && b[s].is_ascii_whitespace() {
            s += 1;
        }
        let quote = b.get(s).copied().filter(|c| *c == b'"' || *c == b'\'');
        s += usize::from(quote.is_some());
        let mut e = s;
        while e < b.len() && Some(b[e]) != quote && (quote.is_some() || b[e] != b')') {
            e += if b[e] == b'\\' { 2 } else { 1 };
        }
        let e = e.min(b.len());
        let raw = &text[s..e];
        if !raw.starts_with("data:") {
            out.push((s, e, raw.replace("\\\"", "\"").replace("\\\\", "\\")));
        }
        at = e;
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |x: u8| (x as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            o.push((h * 16 + l) as u8);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// The package file a link points to (`prefix` removed, `?query` / `#fragment` ignored).
fn link_target<'a>(url: &str, prefix: &str, files: &'a BTreeSet<String>) -> Option<&'a String> {
    let rest = if prefix.is_empty() { url } else { url.strip_prefix(prefix)? };
    let name = percent_decode(rest.split(['?', '#']).next().unwrap_or(""));
    files.get(&name)
}

/// The stylesheet with `web.url_prefix` removed from its font links, so they point at the files
/// next to it; returns it with the names of the files it links to and the links it could not resolve.
fn relink_css(css: &str, prefix: &str, files: &BTreeSet<String>) -> (String, Vec<String>, Vec<String>) {
    let (mut out, mut last) = (String::new(), 0);
    let (mut hit, mut miss) = (Vec::new(), Vec::new());
    for (s, e, url) in css_urls(css) {
        match link_target(&url, prefix, files) {
            Some(name) => {
                hit.push(name.clone());
                if !prefix.is_empty() {
                    out.push_str(&css[last..s]);
                    out.push_str(&css[s..e].replacen(prefix, "", 1));
                    last = e;
                }
            }
            None => miss.push(url),
        }
    }
    out.push_str(&css[last..]);
    (out, hit, miss)
}

// ---- writing -------------------------------------------------------------------------------------------

struct Item {
    path: String,
    data: Vec<u8>,
}

/// Build the package for the files of `report` (read from `report.output_dir`) and write it.
pub fn package(cfg: &Config, report: &BuildReport) -> Result<Packaged> {
    let (prep, mut diags) = prepare(cfg)?;
    let mut done = write(cfg, report, &prep)?;
    diags.append(&mut done.diagnostics);
    done.diagnostics = diags;
    Ok(done)
}

/// Package the files of an existing build in `cfg.output.dir` (found through its `myfonty.json`)
/// without rebuilding. The result is that build's report plus the zip.
pub fn package_existing(cfg: &Config) -> Result<BuildReport> {
    let mut report = load_report(&cfg.output.dir)?;
    let done = package(cfg, &report)?;
    report.artifacts.retain(|a| a.file_name != done.artifact.file_name);
    report.artifacts.push(done.artifact);
    report.diagnostics = crate::suppress(cfg, done.diagnostics);
    Ok(report)
}

/// Read the report of the last build back from the output folder's `myfonty.json`.
pub fn load_report(dir: &Path) -> Result<BuildReport> {
    let path = dir.join(crate::MANIFEST_NAME);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        Error::Config(format!("no build to package: cannot read {} ({e}); build first", path.display()))
    })?;
    let bad = |m: &str| Error::Config(format!("{} is not a MyFonty manifest ({m})", path.display()));
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| bad(&e.to_string()))?;
    let s = |p: &str| v["font"][p].as_str().unwrap_or_default().to_string();
    let artifacts = serde_json::from_value::<Vec<Artifact>>(v["artifacts"].clone()).map_err(|e| bad(&e.to_string()))?;
    let mut artifacts = artifacts;
    // The manifest cannot list itself; the build report does.
    artifacts.push(Artifact { file_name: crate::MANIFEST_NAME.into(), size: text.len() as u64, ..Default::default() });
    let weights = v["weights"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|w| WeightSummary {
                    name: w["name"].as_str().unwrap_or_default().into(),
                    weight: w["weight"].as_u64().unwrap_or(400) as u16,
                    synthetic: w["synthetic"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(BuildReport {
        family: s("family"),
        subfamily: s("style"),
        version: s("version"),
        new_version: None,
        glyph_count: v["glyph_count"].as_u64().unwrap_or(0) as usize,
        kerning_pairs: v["kerning"]["pairs"].as_u64().unwrap_or(0) as usize,
        output_dir: dir.to_path_buf(),
        artifacts,
        diagnostics: Vec::new(),
        weights,
        italic: None,
    })
}

pub(crate) fn write(cfg: &Config, report: &BuildReport, prep: &Prepared) -> Result<Packaged> {
    let name = explicit_name(cfg)?.unwrap_or_else(|| default_name(&report.family, &report.version));
    let zip_name = format!("{name}.zip");
    let mut diags = Vec::new();
    let missing = |a: &Artifact, why: String| {
        Error::Diagnostics(vec![
            Diagnostic::error(MF124, format!("cannot package `{}`: {why}; build again", a.file_name))
                .with_file(report.output_dir.join(&a.file_name)),
        ])
    };

    // 1. the built files, verified against what the build recorded
    let mut built: Vec<(&Artifact, Vec<u8>)> = Vec::new();
    for a in
        report.artifacts.iter().filter(|a| a.file_name != zip_name && !a.file_name.to_lowercase().ends_with(".zip"))
    {
        if !name_is_safe(&a.file_name) || a.file_name.starts_with('.') {
            return Err(missing(a, "the name is not a plain file name".into()));
        }
        let bytes = std::fs::read(report.output_dir.join(&a.file_name)).map_err(|e| missing(a, e.to_string()))?;
        if a.sha256.as_deref().is_some_and(|h| h != myfonty_web::sha256_hex(&bytes)) {
            return Err(missing(a, "it changed since the build".into()));
        }
        built.push((a, bytes));
    }
    let names: BTreeSet<String> = built.iter().map(|(a, _)| a.file_name.clone()).collect();

    // 2. place them: fonts/ and web/ (+ links of the stylesheet and specimen)
    let mut items: Vec<Item> = Vec::new();
    let mut copies: BTreeSet<String> = BTreeSet::new();
    let (mut rewritten, mut unresolved, mut linked) = (0usize, Vec::new(), 0usize);
    for (a, bytes) in &built {
        let ext = ext_of(&a.file_name);
        let mut data = bytes.clone();
        let dir = match (a.format, ext.as_str()) {
            (Some(Format::Ttf | Format::Otf), _) | (None, "ttf" | "otf") => "fonts",
            (Some(_), _) | (None, "css" | "html" | "htm") => "web",
            _ => "",
        };
        if a.format.is_none() && ext == "css" {
            if let Ok(text) = std::str::from_utf8(bytes) {
                let (out, hit, miss) = relink_css(text, &cfg.web.url_prefix, &names);
                rewritten += usize::from(out != text);
                linked += hit.len();
                unresolved.extend(miss);
                copies.extend(hit.into_iter().filter(|n| matches!(ext_of(n).as_str(), "ttf" | "otf")));
                data = out.into_bytes();
            }
        } else if a.format.is_none()
            && matches!(ext.as_str(), "html" | "htm")
            && let Ok(text) = std::str::from_utf8(bytes)
        {
            for (_, _, url) in css_urls(text) {
                if let Some(n) = link_target(&url, "", &names).filter(|n| matches!(ext_of(n).as_str(), "ttf" | "otf")) {
                    copies.insert(n.clone());
                }
            }
        }
        let path = if dir.is_empty() { a.file_name.clone() } else { format!("{dir}/{}", a.file_name) };
        items.push(Item { path, data });
    }
    for n in &copies {
        if let Some((_, b)) = built.iter().find(|(a, _)| &a.file_name == n) {
            items.push(Item { path: format!("web/{n}"), data: b.clone() });
        }
    }
    if linked > 0 || !unresolved.is_empty() {
        let note = format!(
            "stylesheet links: {linked} font link(s) point at files in web/{}{}",
            if rewritten > 0 {
                format!("; web.url_prefix `{}` was removed from them", cfg.web.url_prefix)
            } else {
                String::new()
            },
            if copies.is_empty() {
                String::new()
            } else {
                format!("; {} TTF/OTF copied next to the stylesheet", copies.len())
            }
        );
        if unresolved.is_empty() {
            diags.push(Diagnostic::info(MF125, note));
        } else {
            diags.push(Diagnostic::warning(
                MF125,
                format!(
                    "{note}; {} link(s) point outside the package and were left as they are: {}",
                    unresolved.len(),
                    unresolved.join(", ")
                ),
            ));
        }
    }

    // 3. licence, extras, readme, checksums
    let license_bytes = prep.license_file.clone().or_else(|| prep.license.text.clone().map(String::into_bytes));
    let mut license_name = None;
    if let Some(b) = license_bytes {
        if prep.license_file.is_none() && prep.license.id == Some("ofl") {
            items.push(Item { path: "OFL.txt".into(), data: b.clone() });
        }
        license_name = Some("LICENSE.txt");
        items.push(Item { path: "LICENSE.txt".into(), data: b });
    }
    for (n, b) in &prep.extras {
        items.push(Item { path: n.clone(), data: b.clone() });
    }
    if cfg.package.readme {
        let text = readme(cfg, report, &prep.license, license_name, &items, prep.license_file.is_some());
        items.push(Item { path: "README.txt".into(), data: text.into_bytes() });
    }
    let mut seen = BTreeSet::new();
    for it in &items {
        if !seen.insert(it.path.to_lowercase()) {
            return Err(Error::Config(format!("two files would both be called `{}` in the package", it.path)));
        }
    }
    if cfg.package.checksums {
        let mut lines: Vec<String> =
            items.iter().map(|i| format!("{}  {}\n", myfonty_web::sha256_hex(&i.data), i.path)).collect();
        lines.sort_by(|a, b| a[66..].cmp(&b[66..]));
        items.push(Item { path: "CHECKSUMS.sha256".into(), data: lines.concat().into_bytes() });
    }

    // 4. zip, write atomically
    let files: Vec<File> = items
        .into_iter()
        .map(|i| {
            let packed = matches!(ext_of(&i.path).as_str(), "woff" | "woff2");
            File {
                name: format!("{name}/{}", i.path),
                data: i.data,
                method: if packed { Method::Store } else { Method::Deflate },
            }
        })
        .collect();
    let when = zip_stamp(cfg).map_or(DosTime::EPOCH, DosTime::from_unix);
    let bytes = write_zip(&files, when)?;
    crate::output::check_no_input_overwrite(cfg, std::slice::from_ref(&zip_name))?;
    crate::output::write_all(&report.output_dir, &[(zip_name.clone(), bytes.clone())])?;
    let artifact = Artifact {
        file_name: zip_name.clone(),
        size: bytes.len() as u64,
        sha256: Some(myfonty_web::sha256_hex(&bytes)),
        ..Default::default()
    };
    diags.insert(
        0,
        Diagnostic::new(
            Severity::Info,
            MF120,
            format!("packaged {} files ({} KB) into {zip_name}", files.len(), bytes.len().div_ceil(1024)),
        )
        .with_file(report.output_dir.join(&zip_name)),
    );
    Ok(Packaged { artifact, diagnostics: crate::suppress(cfg, diags) })
}

// ---- README --------------------------------------------------------------------------------------------

fn readme(
    cfg: &Config,
    r: &BuildReport,
    lic: &Resolved,
    lic_file: Option<&str>,
    items: &[Item],
    own_file: bool,
) -> String {
    let n = &cfg.names;
    let has = |f: &str| items.iter().any(|i| i.path.starts_with(f));
    let exts: BTreeSet<String> = items
        .iter()
        .filter(|i| i.path.starts_with("fonts/") || i.path.starts_with("web/"))
        .map(|i| ext_of(&i.path).to_uppercase())
        .filter(|e| e != "CSS" && e != "HTML")
        .collect();
    let title = format!("{} {}", r.family, r.version);
    let mut o = format!("{title}\n{}\n\n", "=".repeat(title.chars().count()));
    let mut line = |k: &str, v: &str| {
        if !v.trim().is_empty() {
            o.push_str(&format!("{k:<11}{}\n", v.trim()));
        }
    };
    line("Designer:", &n.designer);
    line("", &n.designer_url);
    line("Publisher:", &n.manufacturer);
    line("", &n.vendor_url);
    line("Copyright:", &n.copyright);
    let licence = match lic_file {
        Some(_) if own_file => "see LICENSE.txt".to_string(),
        Some(_) => lic.label.clone(),
        None => "none included (see the note at the end of this file)".to_string(),
    };
    line("Licence:", &licence);
    line("", if lic_file.is_some() && !own_file { &lic.url } else { "" });
    line(
        "Built with:",
        &format!(
            "MyFonty {}{}",
            env!("CARGO_PKG_VERSION"),
            zip_stamp(cfg).map_or(String::new(), |t| format!(", {}", date_of(t)))
        ),
    );
    o.push_str(&format!("Formats:   {}\n", exts.into_iter().collect::<Vec<_>>().join(", ")));
    if !n.description.trim().is_empty() {
        o.push_str(&format!("\n{}\n", n.description.trim()));
    }
    o.push_str("\nStyles\n------\n");
    let italic = r.artifacts.iter().any(|a| a.italic);
    if r.weights.is_empty() {
        let style = if r.subfamily.is_empty() { "Regular" } else { &r.subfamily };
        o.push_str(&format!("  {style}\n"));
        if italic {
            o.push_str(&format!("  {}\n", myfonty_model::italic_style_name(style)));
        }
    } else {
        if r.artifacts.iter().any(|a| a.variable) {
            o.push_str("  Variable font (every weight in one file)\n");
        }
        for w in &r.weights {
            o.push_str(&format!("  {} ({}){}\n", w.name, w.weight, if w.synthetic { ", synthesized" } else { "" }));
        }
        if italic {
            o.push_str("  An italic of every style above (files ending in Italic");
            if r.artifacts.iter().any(|a| a.variable && a.italic) {
                o.push_str(", and a variable italic font named ...-Italic-VF");
            }
            o.push_str(")\n");
        }
    }
    o.push_str("\nWhat is in this folder\n----------------------\n");
    for (p, t) in [
        ("fonts/", "fonts to install on a computer (TTF, OTF)"),
        ("web/", "fonts, stylesheet and specimen page for websites; upload this folder as it is"),
        ("LICENSE.txt", "the licence; keep it with every copy of the font"),
        ("README.txt", "this file"),
        ("CHECKSUMS.sha256", "SHA-256 of every file: run `sha256sum -c CHECKSUMS.sha256` here to verify"),
        ("myfonty.json", "machine-readable description of the build (file names are those of the build folder)"),
    ] {
        if has(p) || (p == "README.txt") || (p == "CHECKSUMS.sha256" && cfg.package.checksums) {
            o.push_str(&format!("  {p:<18}{t}\n"));
        }
    }
    o.push_str(
        "\nInstalling on a computer\n------------------------\n  macOS    open a font in fonts/ and click Install Font (Font Book), or copy it to ~/Library/Fonts.\n  Windows  right-click a font in fonts/ and choose Install (or Install for all users).\n  Linux    copy the fonts to ~/.local/share/fonts and run `fc-cache -f`.\n  Install either the TTF or the OTF of a style, not both.\n",
    );
    if has("web/") {
        let css = items.iter().find(|i| i.path.starts_with("web/") && ext_of(&i.path) == "css");
        o.push_str("\nUsing it on a website\n---------------------\n");
        match css {
            Some(c) => o.push_str(&format!(
                "  Upload the web/ folder, then link the stylesheet; it contains the @font-face rules:\n    <link rel=\"stylesheet\" href=\"web/{}\">\n    body {{ font-family: \"{}\", sans-serif; }}\n  Open the specimen page in web/ to see the font in a browser.\n",
                c.path.trim_start_matches("web/"),
                r.family
            )),
            None => o.push_str("  Add an @font-face rule that points at the WOFF2 (and WOFF) files in web/.\n"),
        }
    }
    if lic_file.is_none() {
        o.push_str("\nLicence\n-------\n  This package contains no licence file. Ask the copyright holder how the font may be used.\n");
    }
    o
}
