//! Folder scan: list `.svg` files, resolve their stems, detect conflicts.
//!
//! No geometry is parsed here. Diagnostics emitted:
//!
//! | code  | severity | meaning |
//! |-------|----------|---------|
//! | MF010 | Error    | input directory missing, not a directory, unreadable, or without usable `.svg` files |
//! | MF011 | Error / Info | two files map to the same glyph; `Info` when `input.prefer` resolved it |
//! | MF012 | Warning  | file names that differ only in letter case |
//! | MF013 | Warning  | stem could not be mapped to Unicode (glyph kept unencoded) |
//! | MF014 | Warning  | file or sub-directory could not be read (skipped) |
//! | MF026 | Error    | more `.svg` files than `input.limits.max_files` |

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use myfonty_model::{Config, ConflictPolicy, Diagnostic, GlyphOverride, Result};

use crate::naming::{normalize, resolve_stem, unique_glyph_names};
use crate::{Mapping, ScanEntry, ScanResult};

/// Sub-directory nesting limit when `input.recursive` is set (guards against pathological trees).
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone)]
struct Found {
    path: PathBuf,
    /// Path relative to the input directory (sort key, case-collision grouping).
    rel: PathBuf,
    size: u64,
}

/// See module docs. Never fails for user-data problems: they become diagnostics.
pub(crate) fn scan(cfg: &Config) -> Result<ScanResult> {
    cfg.input.limits.check()?;
    let mut diags = Vec::new();
    let dir = &cfg.input.dir;

    if dir.as_os_str().is_empty() {
        diags.push(Diagnostic::error(
            "MF010",
            "no input directory configured (set `input.dir` or pass the folder with the SVG glyphs)",
        ));
        return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
    }
    match fs::metadata(dir) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            diags.push(
                Diagnostic::error("MF010", format!("input path `{}` is not a directory", dir.display())).with_file(dir),
            );
            return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
        }
        Err(e) => {
            diags.push(
                Diagnostic::error("MF010", format!("input directory `{}` cannot be read: {e}", dir.display()))
                    .with_file(dir),
            );
            return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
        }
    }
    if let Err(e) = fs::read_dir(dir) {
        diags.push(
            Diagnostic::error("MF010", format!("input directory `{}` cannot be listed: {e}", dir.display()))
                .with_file(dir),
        );
        return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
    }

    let mut found = collect_svgs(dir, cfg.input.recursive, cfg.input.limits.max_files, &mut diags);
    if found.len() > cfg.input.limits.max_files {
        diags.push(
            Diagnostic::error(
                "MF026",
                format!(
                    "`{}` contains more than {} .svg files (`input.limits.max_files`); nothing was imported. Split the project or raise the limit",
                    dir.display(),
                    cfg.input.limits.max_files
                ),
            )
            .with_file(dir),
        );
        return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
    }
    found.sort_by(|a, b| a.rel.cmp(&b.rel));

    if found.is_empty() {
        let hint = if cfg.input.recursive { "" } else { " (enable `input.recursive` to search sub-directories)" };
        diags.push(
            Diagnostic::error("MF010", format!("input directory `{}` contains no .svg files{hint}", dir.display()))
                .with_file(dir),
        );
        return Ok(ScanResult { entries: Vec::new(), diagnostics: diags });
    }

    let overrides: HashMap<String, &GlyphOverride> = cfg.glyphs.iter().map(|(k, v)| (normalize(k), v)).collect();

    let mut entries: Vec<ScanEntry> = Vec::with_capacity(found.len());
    let mut sizes: Vec<u64> = Vec::with_capacity(found.len());
    let mut kept_rel: Vec<&Path> = Vec::with_capacity(found.len());
    let mut ignored = 0usize;
    for f in &found {
        let stem = stem_of(&f.path);
        let over = overrides.get(stem.as_str()).copied();
        if over.is_some_and(|o| o.ignore) {
            ignored += 1;
            continue;
        }
        let resolved = resolve_stem(&stem, over);
        if resolved.mapping == Mapping::Unmapped {
            diags.push(unmapped_diag(&f.path, &stem, over));
        }
        entries.push(ScanEntry {
            file: f.path.clone(),
            stem,
            mapping: resolved.mapping,
            glyph_name: resolved.glyph_name,
        });
        sizes.push(f.size);
        kept_rel.push(&f.rel);
    }

    if entries.is_empty() {
        diags.push(
            Diagnostic::error(
                "MF010",
                format!("all {ignored} .svg file(s) in `{}` are ignored by `[glyphs]` overrides", dir.display()),
            )
            .with_file(dir),
        );
        return Ok(ScanResult { entries, diagnostics: diags });
    }

    diags.extend(case_collisions(&kept_rel, &entries));

    let dropped = resolve_conflicts(&entries, &sizes, cfg.input.prefer, &mut diags);
    let mut kept = Vec::with_capacity(entries.len());
    for (i, e) in entries.into_iter().enumerate() {
        if !dropped.contains(&i) {
            kept.push(e);
        }
    }
    let mut names: Vec<String> = kept.iter().map(|e| e.glyph_name.clone()).collect();
    unique_glyph_names(&mut names);
    for (e, n) in kept.iter_mut().zip(names) {
        e.glyph_name = n;
    }

    Ok(ScanResult { entries: kept, diagnostics: diags })
}

/// NFC file stem (lossy for non-UTF-8 names).
fn stem_of(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    normalize(&stem)
}

fn file_name_of(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn unmapped_diag(path: &Path, stem: &str, over: Option<&GlyphOverride>) -> Diagnostic {
    let name = file_name_of(path);
    let msg = match over.and_then(|o| o.unicode.as_deref()).filter(|u| !u.trim().is_empty()) {
        Some(u) => {
            format!("`[glyphs]` override for `{name}` has unusable `unicode = \"{u}\"`; the glyph is kept unencoded")
        }
        None => format!(
            "`{name}` does not map to a Unicode character; the glyph is kept unencoded. Rename it (e.g. `U+0041.svg`, `A.svg`, `f_i.svg`, `a.alt.svg`) or add a `[glyphs.\"{stem}\"]` override (see docs/GLYPH-NAMING.md)"
        ),
    };
    Diagnostic::warning("MF013", msg).with_file(path).with_glyph(stem)
}

fn is_svg(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// Hidden files and macOS AppleDouble (`._x.svg`) files are skipped; `.notdef.svg` is the
/// one dot-file the naming rules give a meaning.
fn is_skipped_name(name: &str) -> bool {
    name.starts_with('.') && !name.eq_ignore_ascii_case(".notdef.svg")
}

/// Walk `root` (recursively when asked) and return every readable `.svg` file. Stops as soon as
/// more than `max_files` were found (the caller reports `MF026`).
fn collect_svgs(root: &Path, recursive: bool, max_files: usize, diags: &mut Vec<Diagnostic>) -> Vec<Found> {
    let mut out = Vec::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();
    if let Ok(c) = fs::canonicalize(root) {
        visited.insert(c);
    }
    // (directory, depth); processed in a deterministic order.
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                diags.push(
                    Diagnostic::warning("MF014", format!("cannot read directory `{}`: {e}", dir.display()))
                        .with_file(&dir),
                );
                continue;
            }
        };
        let mut names: Vec<std::ffi::OsString> = Vec::new();
        for entry in rd {
            match entry {
                Ok(e) => names.push(e.file_name()),
                Err(e) => diags.push(
                    Diagnostic::warning("MF014", format!("cannot list an entry of `{}`: {e}", dir.display()))
                        .with_file(&dir),
                ),
            }
        }
        names.sort();
        let mut subdirs = Vec::new();
        for name in names {
            let lossy = name.to_string_lossy();
            if is_skipped_name(&lossy) {
                continue;
            }
            let path = dir.join(&name);
            // `fs::metadata` follows symlinks: a symlinked glyph file is a glyph file.
            let meta = match fs::metadata(&path) {
                Ok(m) => m,
                Err(e) => {
                    if is_svg(&path) {
                        diags.push(
                            Diagnostic::warning("MF014", format!("cannot read `{}`: {e}; skipped", path.display()))
                                .with_file(&path),
                        );
                    }
                    continue;
                }
            };
            if meta.is_dir() {
                if recursive && depth < MAX_DEPTH {
                    let fresh = fs::canonicalize(&path).map(|c| visited.insert(c)).unwrap_or(true);
                    if fresh {
                        subdirs.push(path);
                    }
                }
                continue;
            }
            if !meta.is_file() || !is_svg(&path) || path.file_stem().is_none_or(|s| s.is_empty()) {
                continue;
            }
            if let Err(e) = fs::File::open(&path) {
                diags.push(
                    Diagnostic::warning("MF014", format!("cannot read `{}`: {e}; skipped", path.display()))
                        .with_file(&path),
                );
                continue;
            }
            let rel = path.strip_prefix(root).map(Path::to_path_buf).unwrap_or_else(|_| PathBuf::from(&name));
            out.push(Found { path, rel, size: meta.len() });
            if out.len() > max_files {
                return out;
            }
        }
        // Reverse so the stack pops them in sorted order.
        for d in subdirs.into_iter().rev() {
            stack.push((d, depth + 1));
        }
    }
    out
}

/// MF012: files in one directory whose names differ only in letter case.
fn case_collisions(rels: &[&Path], entries: &[ScanEntry]) -> Vec<Diagnostic> {
    let mut groups: BTreeMap<(PathBuf, String), Vec<usize>> = BTreeMap::new();
    for (i, rel) in rels.iter().enumerate() {
        let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let key = normalize(&file_name_of(rel)).to_lowercase();
        groups.entry((parent, key)).or_default().push(i);
    }
    let mut out = Vec::new();
    for idxs in groups.values().filter(|g| g.len() > 1) {
        let names: Vec<String> = idxs.iter().map(|&i| format!("`{}`", file_name_of(&entries[i].file))).collect();
        let advice = idxs
            .iter()
            .filter_map(|&i| match entries[i].mapping {
                Mapping::Codepoint(c) => Some(format!("U+{:04X}.svg", c as u32)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let advice = if advice.len() == idxs.len() {
            format!("rename them to `{}`", advice.join("` and `"))
        } else {
            "rename them using the `U+XXXX` form".to_string()
        };
        out.push(
            Diagnostic::warning(
                "MF012",
                format!(
                    "{} differ only in letter case; macOS and Windows volumes treat them as one file, so one would silently replace the other. Use `U+XXXX` names: {advice}",
                    names.join(" and ")
                ),
            )
            .with_file(&entries[idxs[0]].file)
            .with_glyph(&entries[idxs[0]].stem),
        );
    }
    out
}

/// Identity of what an entry produces; two entries with the same key collide.
fn mapping_key(m: &Mapping) -> Option<String> {
    match m {
        Mapping::NotDef => Some(".notdef".to_string()),
        Mapping::Codepoint(c) => Some(format!("U+{:04X}", *c as u32)),
        Mapping::Ligature(cs) => Some(cs.iter().map(|c| format!("U+{:04X}", *c as u32)).collect::<Vec<_>>().join("_")),
        Mapping::Alternate { base, tag } => mapping_key(base).map(|b| format!("{b}.{tag}")),
        Mapping::Unmapped => None,
    }
}

fn describe_key(m: &Mapping, key: &str) -> String {
    match m {
        Mapping::Codepoint(c) if !c.is_control() && !c.is_whitespace() => format!("{key} ('{c}')"),
        _ => key.to_string(),
    }
}

/// MF011. Returns the indices of entries dropped by a `prefer` policy.
fn resolve_conflicts(
    entries: &[ScanEntry],
    sizes: &[u64],
    policy: ConflictPolicy,
    diags: &mut Vec<Diagnostic>,
) -> HashSet<usize> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some(k) = mapping_key(&e.mapping) {
            groups.entry(k).or_default().push(i);
        }
    }
    // Report in file order, not key order.
    let mut conflicts: Vec<(String, Vec<usize>)> = groups.into_iter().filter(|(_, g)| g.len() > 1).collect();
    conflicts.sort_by_key(|(_, g)| g[0]);

    let mut dropped = HashSet::new();
    for (key, idxs) in conflicts {
        let desc = describe_key(&entries[idxs[0]].mapping, &key);
        let file_list = |ix: &[usize]| {
            ix.iter().map(|&i| format!("`{}`", file_name_of(&entries[i].file))).collect::<Vec<_>>().join(", ")
        };
        let winner = match policy {
            ConflictPolicy::Error => {
                diags.push(
                    Diagnostic::error(
                        "MF011",
                        format!(
                            "{} all map to {desc}: {}. Rename or remove all but one, add a `[glyphs]` override, or choose `--prefer first|last|largest`",
                            idxs.len(),
                            file_list(&idxs)
                        ),
                    )
                    .with_file(&entries[idxs[0]].file)
                    .with_glyph(&entries[idxs[0]].stem),
                );
                continue;
            }
            ConflictPolicy::First => idxs[0],
            ConflictPolicy::Last => idxs[idxs.len() - 1],
            // max_by_key returns the last maximum; reverse so ties keep the first file.
            ConflictPolicy::Largest => idxs.iter().rev().copied().max_by_key(|&i| sizes[i]).unwrap_or(idxs[0]),
        };
        let how = match policy {
            ConflictPolicy::First => "first",
            ConflictPolicy::Last => "last",
            _ => "largest",
        };
        for &i in idxs.iter().filter(|&&i| i != winner) {
            dropped.insert(i);
            diags.push(
                Diagnostic::info(
                    "MF011",
                    format!(
                        "`{}` and `{}` both map to {desc}; using `{}` (prefer = {how})",
                        file_name_of(&entries[winner].file),
                        file_name_of(&entries[i].file),
                        file_name_of(&entries[winner].file)
                    ),
                )
                .with_file(&entries[i].file)
                .with_glyph(&entries[i].stem),
            );
        }
    }
    dropped
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::Severity;
    use std::fs;
    use tempfile::TempDir;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"/>";

    fn write(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, body).unwrap();
    }

    fn cfg_for(dir: &Path) -> Config {
        let mut cfg = Config::default();
        cfg.input.dir = dir.to_path_buf();
        cfg
    }

    fn codes(r: &ScanResult) -> Vec<(&str, Severity)> {
        r.diagnostics.iter().map(|d| (d.code.as_str(), d.severity)).collect()
    }

    fn stems(r: &ScanResult) -> Vec<&str> {
        r.entries.iter().map(|e| e.stem.as_str()).collect()
    }

    #[test]
    fn too_many_files_is_mf026() {
        let t = TempDir::new().unwrap();
        for c in 'a'..='f' {
            write(t.path(), &format!("{c}.svg"), SVG);
        }
        let mut cfg = cfg_for(t.path());
        cfg.input.limits.max_files = 5;
        let r = scan(&cfg).unwrap();
        assert_eq!(codes(&r), [("MF026", Severity::Error)]);
        assert!(r.entries.is_empty());
        // exactly at the limit is fine
        cfg.input.limits.max_files = 6;
        let r = scan(&cfg).unwrap();
        assert_eq!(r.entries.len(), 6);
        assert!(r.diagnostics.iter().all(|d| d.code != "MF026"));
        // a zero limit is a configuration error, not a silent "nothing imported"
        cfg.input.limits.max_files = 0;
        assert!(matches!(scan(&cfg), Err(myfonty_model::Error::Config(_))));
    }

    #[test]
    fn missing_and_empty_dir_is_mf010() {
        let t = TempDir::new().unwrap();
        let r = scan(&cfg_for(&t.path().join("nope"))).unwrap();
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);
        assert!(r.entries.is_empty());

        let r = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);
        assert!(r.diagnostics[0].message.contains("no .svg"));

        let r = scan(&Config::default()).unwrap();
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);

        write(t.path(), "a.txt", "x");
        let r = scan(&cfg_for(&t.path().join("a.txt"))).unwrap();
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);
        assert!(r.diagnostics[0].message.contains("not a directory"));
    }

    #[test]
    fn lists_sorted_case_insensitive_ext_and_skips_hidden() {
        let t = TempDir::new().unwrap();
        for n in [
            "b.svg",
            "A.SVG",
            "c.Svg",
            "._d.svg",
            ".hidden.svg",
            "e.txt",
            "f.svgz",
            "g",
            ".DS_Store",
            ".notdef.svg",
            "U+0041.svg",
        ] {
            write(t.path(), n, SVG);
        }
        let r = scan(&cfg_for(t.path())).unwrap();
        let files: Vec<String> = r.entries.iter().map(|e| file_name_of(&e.file)).collect();
        // byte order: '.' < '+'? sorted by OsString compare of file names
        assert_eq!(files, [".notdef.svg", "A.SVG", "U+0041.svg", "b.svg", "c.Svg"]);
        assert_eq!(r.entries[0].mapping, Mapping::NotDef);
        assert_eq!(r.entries[0].glyph_name, ".notdef");
        assert_eq!(r.entries[1].stem, "A");
        assert!(r.diagnostics.iter().all(|d| d.code == "MF011" || d.code == "MF012"), "{:?}", r.diagnostics);
    }

    #[test]
    fn order_is_deterministic() {
        let t = TempDir::new().unwrap();
        for n in ["z", "a", "m", "U+0042", "U+0041", "f_i"] {
            write(t.path(), &format!("{n}.svg"), SVG);
        }
        let a = scan(&cfg_for(t.path())).unwrap();
        let b = scan(&cfg_for(t.path())).unwrap();
        let names = |r: &ScanResult| r.entries.iter().map(|e| e.glyph_name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&a), names(&b));
        assert_eq!(stems(&a), ["U+0041", "U+0042", "a", "f_i", "m", "z"]);
    }

    #[test]
    fn resolves_mappings_and_names() {
        let t = TempDir::new().unwrap();
        for n in ["U+0041", "a", "\u{20AC}", "f_i", "g.ss01", "logo"] {
            write(t.path(), &format!("{n}.svg"), SVG);
        }
        let r = scan(&cfg_for(t.path())).unwrap();
        let by = |stem: &str| r.entries.iter().find(|e| e.stem == stem).unwrap();
        assert_eq!(by("U+0041").mapping, Mapping::Codepoint('A'));
        assert_eq!(by("U+0041").glyph_name, "A");
        assert_eq!(by("\u{20AC}").glyph_name, "Euro");
        assert_eq!(by("f_i").mapping, Mapping::Ligature(vec!['f', 'i']));
        assert!(matches!(by("g.ss01").mapping, Mapping::Alternate { .. }));
        assert_eq!(by("logo").mapping, Mapping::Unmapped);
        assert_eq!(by("logo").glyph_name, "logo");
        // MF013 for `logo` only
        let mf013: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF013").collect();
        assert_eq!(mf013.len(), 1);
        assert_eq!(mf013[0].severity, Severity::Warning);
        assert!(mf013[0].file.as_ref().unwrap().ends_with("logo.svg"));
    }

    #[test]
    fn nfd_file_names_are_normalised() {
        let t = TempDir::new().unwrap();
        // NFD name; filesystems that normalise (APFS keeps it, HFS+ would convert) both work.
        write(t.path(), "e\u{301}.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].stem, "\u{E9}");
        assert_eq!(r.entries[0].mapping, Mapping::Codepoint('\u{E9}'));
        assert_eq!(r.entries[0].glyph_name, "eacute");
    }

    #[test]
    fn recursive_flag() {
        let t = TempDir::new().unwrap();
        write(t.path(), "a.svg", SVG);
        write(t.path(), "sub/b.svg", SVG);
        write(t.path(), "sub/deeper/c.svg", SVG);
        write(t.path(), ".git/d.svg", SVG);
        write(t.path(), "sub/._e.svg", SVG);
        let flat = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(stems(&flat), ["a"]);
        let mut cfg = cfg_for(t.path());
        cfg.input.recursive = true;
        let deep = scan(&cfg).unwrap();
        assert_eq!(stems(&deep), ["a", "b", "c"]);
        assert!(deep.diagnostics.is_empty(), "{:?}", deep.diagnostics);
    }

    #[test]
    fn only_subdirs_without_recursive_hints() {
        let t = TempDir::new().unwrap();
        write(t.path(), "sub/b.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);
        assert!(r.diagnostics[0].message.contains("recursive"));
    }

    #[test]
    fn mf011_same_codepoint_is_error_by_default() {
        let t = TempDir::new().unwrap();
        write(t.path(), "A.svg", SVG);
        write(t.path(), "U+0041.svg", SVG);
        write(t.path(), "uni0041.svg", SVG);
        write(t.path(), "b.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        let errs: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF011").collect();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].severity, Severity::Error);
        for f in ["A.svg", "U+0041.svg", "uni0041.svg"] {
            assert!(errs[0].message.contains(f), "{}", errs[0].message);
        }
        // entries are kept (the caller must fail on the error) and glyph names stay unique
        assert_eq!(r.entries.len(), 4);
        let mut names: Vec<_> = r.entries.iter().map(|e| e.glyph_name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 4);
    }

    #[test]
    fn mf011_prefer_policies() {
        let t = TempDir::new().unwrap();
        write(t.path(), "A.svg", &format!("{SVG}<!-- padding padding padding -->"));
        write(t.path(), "U+0041.svg", SVG);
        write(
            t.path(),
            "uni0041.svg",
            &format!("{SVG}<!-- much more padding padding padding padding padding padding -->"),
        );

        let run = |p: ConflictPolicy| {
            let mut cfg = cfg_for(t.path());
            cfg.input.prefer = p;
            scan(&cfg).unwrap()
        };
        let first = run(ConflictPolicy::First);
        assert_eq!(stems(&first), ["A"]);
        let last = run(ConflictPolicy::Last);
        assert_eq!(stems(&last), ["uni0041"]);
        let largest = run(ConflictPolicy::Largest);
        assert_eq!(stems(&largest), ["uni0041"]);
        for r in [&first, &last, &largest] {
            let infos: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF011").collect();
            assert_eq!(infos.len(), 2);
            assert!(infos.iter().all(|d| d.severity == Severity::Info));
            assert!(!r.diagnostics.iter().any(|d| d.severity == Severity::Error));
            assert_eq!(r.entries[0].glyph_name, "A");
        }
    }

    #[test]
    fn largest_ties_keep_first_file() {
        let t = TempDir::new().unwrap();
        write(t.path(), "A.svg", SVG);
        write(t.path(), "U+0041.svg", SVG);
        let mut cfg = cfg_for(t.path());
        cfg.input.prefer = ConflictPolicy::Largest;
        assert_eq!(stems(&scan(&cfg).unwrap()), ["A"]);
    }

    #[test]
    fn mf011_covers_ligatures_alternates_and_notdef() {
        let t = TempDir::new().unwrap();
        for n in ["f_i", "U+0066_U+0069", "a.alt", "U+0061.alt", ".notdef", "notdef", "x"] {
            write(t.path(), &format!("{n}.svg"), SVG);
        }
        let r = scan(&cfg_for(t.path())).unwrap();
        let errs = r.diagnostics.iter().filter(|d| d.code == "MF011" && d.severity == Severity::Error).count();
        assert_eq!(errs, 3);
    }

    #[test]
    fn unmapped_files_never_conflict() {
        let t = TempDir::new().unwrap();
        write(t.path(), "logo.svg", SVG);
        write(t.path(), "icon.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.diagnostics.iter().filter(|d| d.code == "MF013").count(), 2);
        assert!(!r.diagnostics.iter().any(|d| d.code == "MF011"));
    }

    #[test]
    fn duplicate_glyph_names_are_made_unique() {
        let t = TempDir::new().unwrap();
        // both sanitise to "my_logo"
        write(t.path(), "my logo.svg", SVG);
        write(t.path(), "my-logo.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        let names: Vec<_> = r.entries.iter().map(|e| e.glyph_name.as_str()).collect();
        assert_eq!(names, ["my_logo", "my_logo.1"]);
    }

    #[test]
    fn overrides_ignore_unicode_and_name() {
        let t = TempDir::new().unwrap();
        for n in ["logo", "skip", "q", "x"] {
            write(t.path(), &format!("{n}.svg"), SVG);
        }
        let mut cfg = cfg_for(t.path());
        cfg.glyphs.insert(
            "logo".into(),
            GlyphOverride { unicode: Some("U+E000".into()), name: Some("brand".into()), ..Default::default() },
        );
        cfg.glyphs.insert("skip".into(), GlyphOverride { ignore: true, ..Default::default() });
        cfg.glyphs.insert("x".into(), GlyphOverride { unicode: Some("U+D800".into()), ..Default::default() });
        let r = scan(&cfg).unwrap();
        assert_eq!(stems(&r), ["logo", "q", "x"]);
        assert_eq!(r.entries[0].mapping, Mapping::Codepoint('\u{E000}'));
        assert_eq!(r.entries[0].glyph_name, "brand");
        assert_eq!(r.entries[2].mapping, Mapping::Unmapped);
        let mf013: Vec<_> = r.diagnostics.iter().filter(|d| d.code == "MF013").collect();
        assert_eq!(mf013.len(), 1);
        assert!(mf013[0].message.contains("unusable"));
    }

    #[test]
    fn override_can_resolve_a_conflict() {
        let t = TempDir::new().unwrap();
        write(t.path(), "A.svg", SVG);
        write(t.path(), "U+0041.svg", SVG);
        let mut cfg = cfg_for(t.path());
        cfg.glyphs.insert("A".into(), GlyphOverride { unicode: Some("U+0391".into()), ..Default::default() });
        let r = scan(&cfg).unwrap();
        assert!(r.diagnostics.is_empty(), "{:?}", r.diagnostics);
        assert_eq!(r.entries.len(), 2);
    }

    #[test]
    fn override_keys_match_nfc() {
        let t = TempDir::new().unwrap();
        write(t.path(), "e\u{301}.svg", SVG);
        let mut cfg = cfg_for(t.path());
        cfg.glyphs.insert("\u{E9}".into(), GlyphOverride { ignore: true, ..Default::default() });
        let r = scan(&cfg).unwrap();
        assert!(r.entries.is_empty());
        assert_eq!(codes(&r), [("MF010", Severity::Error)]);
        assert!(r.diagnostics[0].message.contains("ignored"));
    }

    #[test]
    fn mf012_case_only_collisions() {
        let rels = [Path::new("a.svg"), Path::new("A.svg"), Path::new("b.svg"), Path::new("sub/a.svg")];
        let entries: Vec<ScanEntry> = [("a", 'a'), ("A", 'A'), ("b", 'b'), ("a", 'a')]
            .iter()
            .zip(&rels)
            .map(|((stem, c), rel)| ScanEntry {
                file: rel.to_path_buf(),
                stem: stem.to_string(),
                mapping: Mapping::Codepoint(*c),
                glyph_name: stem.to_string(),
            })
            .collect();
        let d = case_collisions(&rels, &entries);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "MF012");
        assert_eq!(d[0].severity, Severity::Warning);
        assert!(d[0].message.contains("U+0061.svg") && d[0].message.contains("U+0041.svg"), "{}", d[0].message);
    }

    #[test]
    fn mf012_on_disk_when_filesystem_is_case_sensitive() {
        let t = TempDir::new().unwrap();
        write(t.path(), "a.svg", SVG);
        write(t.path(), "A.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        let case_insensitive_fs = r.entries.len() == 1;
        if case_insensitive_fs {
            // macOS default volume: the collision cannot even exist on disk.
            assert!(r.diagnostics.is_empty());
        } else {
            assert_eq!(r.entries.len(), 2);
            assert_eq!(r.diagnostics.iter().filter(|d| d.code == "MF012").count(), 1);
            assert!(!r.diagnostics.iter().any(|d| d.severity == Severity::Error));
        }
    }

    #[cfg(unix)]
    #[test]
    fn mf014_unreadable_file_is_reported_and_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let t = TempDir::new().unwrap();
        write(t.path(), "a.svg", SVG);
        write(t.path(), "b.svg", SVG);
        let b = t.path().join("b.svg");
        fs::set_permissions(&b, fs::Permissions::from_mode(0o000)).unwrap();
        let readable_anyway = fs::File::open(&b).is_ok(); // running as root
        let r = scan(&cfg_for(t.path())).unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o644)).unwrap();
        if readable_anyway {
            return;
        }
        assert_eq!(stems(&r), ["a"]);
        assert_eq!(codes(&r), [("MF014", Severity::Warning)]);
        assert!(r.diagnostics[0].file.as_ref().unwrap().ends_with("b.svg"));
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlink_is_mf014_and_symlink_loops_terminate() {
        use std::os::unix::fs::symlink;
        let t = TempDir::new().unwrap();
        write(t.path(), "a.svg", SVG);
        symlink(t.path().join("missing.svg"), t.path().join("dangling.svg")).unwrap();
        symlink(t.path(), t.path().join("loop")).unwrap();
        let mut cfg = cfg_for(t.path());
        cfg.input.recursive = true;
        let r = scan(&cfg).unwrap();
        assert_eq!(stems(&r), ["a"]);
        assert_eq!(codes(&r), [("MF014", Severity::Warning)]);
    }

    #[test]
    fn directory_named_like_svg_is_not_a_glyph() {
        let t = TempDir::new().unwrap();
        fs::create_dir(t.path().join("weird.svg")).unwrap();
        write(t.path(), "a.svg", SVG);
        let r = scan(&cfg_for(t.path())).unwrap();
        assert_eq!(stems(&r), ["a"]);
    }

    #[test]
    fn public_scan_is_wired() {
        let t = TempDir::new().unwrap();
        write(t.path(), "U+0041.svg", SVG);
        let r = crate::scan(&cfg_for(t.path())).unwrap();
        assert_eq!(r.entries.len(), 1);
    }
}
