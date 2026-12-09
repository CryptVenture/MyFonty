//! Project files: loading, saving, converting and migrating `myfonty.toml` / `.json` / `.myfonty`.
//! See docs/PROJECT-FILE.md.
//!
//! * The format is chosen by extension: `.json` and `.myfonty` are JSON, anything else is TOML.
//! * Files are parsed into a generic value first, migrated to [`CURRENT_FORMAT_VERSION`] when
//!   older, refused when newer, and only then turned into a [`Config`].
//! * Relative `input.dir` / `output.dir` / `masters[].dir` / `package.license_file` / `package.extra` are resolved against the file's folder on load; on save,
//!   paths inside that folder are written relative again, so a project folder can be moved.
//! * Saving is atomic (temporary file in the same folder, then rename).

use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use myfonty_model::{CURRENT_FORMAT_VERSION, Config, Error, Result};
use serde_json::Value;

use crate::version::is_font_version;

/// Extensions recognised as project files (case-insensitive).
pub const PROJECT_EXTENSIONS: [&str; 3] = ["toml", "json", "myfonty"];
/// Default file name used when a folder is opened or `myfonty init` runs.
pub const DEFAULT_PROJECT_FILE: &str = "myfonty.toml";

/// Syntax of a project file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectFormat {
    Toml,
    Json,
}

impl ProjectFormat {
    /// `.json` and `.myfonty` are JSON; everything else (including no extension) is TOML.
    pub fn from_path(path: &Path) -> Self {
        match extension(path).as_deref() {
            Some("json" | "myfonty") => ProjectFormat::Json,
            _ => ProjectFormat::Toml,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ProjectFormat::Toml => "TOML",
            ProjectFormat::Json => "JSON",
        }
    }
}

fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

/// True when `path` has a project-file extension (`.toml`, `.json`, `.myfonty`).
pub fn is_project_file(path: &Path) -> bool {
    extension(path).is_some_and(|e| PROJECT_EXTENSIONS.contains(&e.as_str()))
}

fn generator() -> String {
    format!("myfonty {}", env!("CARGO_PKG_VERSION"))
}

fn err(path: &Path, msg: impl std::fmt::Display) -> Error {
    Error::Config(format!("{}: {msg}", path.display()))
}

// ---- loading -------------------------------------------------------------------------------------

/// A project file read from disk.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProject {
    /// The configuration, migrated to the current format; relative `input.dir` / `output.dir`
    /// are resolved against the file's folder.
    pub config: Config,
    pub format: ProjectFormat,
    /// `format_version` as written in the file (`None` when the key was missing: version 1).
    pub declared_version: Option<u32>,
}

impl LoadedProject {
    /// True when the file is not yet in the current format (older version or no version key).
    pub fn needs_migration(&self) -> bool {
        self.declared_version != Some(CURRENT_FORMAT_VERSION)
    }
}

type MigrationFn = fn(&mut Value) -> Result<()>;

/// `(n, step)`: `step` rewrites a version-`n` document (as generic JSON value) into version `n + 1`.
/// Empty while version 1 is the only format. Add an entry here when `CURRENT_FORMAT_VERSION` grows.
const MIGRATIONS: &[(u32, MigrationFn)] = &[];

/// Upgrade `value` from format `from` to [`CURRENT_FORMAT_VERSION`] using the built-in chain.
pub fn migrate(value: &mut Value, from: u32) -> Result<()> {
    migrate_with(value, from, CURRENT_FORMAT_VERSION, MIGRATIONS)
}

fn migrate_with(value: &mut Value, from: u32, target: u32, chain: &[(u32, MigrationFn)]) -> Result<()> {
    for v in from..target {
        let (_, step) = chain
            .iter()
            .find(|(n, _)| *n == v)
            .ok_or_else(|| Error::Config(format!("no migration from format_version {v} to {}", v + 1)))?;
        step(value)?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("format_version".into(), Value::from(v + 1));
        }
    }
    Ok(())
}

/// Parse `text` as a project file of `format`. `origin` is only used in error messages.
/// Paths are returned exactly as written (see [`resolve_paths`]).
fn parse_text(origin: &Path, text: &str, format: ProjectFormat) -> Result<(Config, Option<u32>)> {
    let generic: Value = match format {
        ProjectFormat::Json => {
            serde_json::from_str(text).map_err(|e| err(origin, format_args!("not valid JSON: {e}")))?
        }
        ProjectFormat::Toml => {
            let table: toml::Table = toml::from_str(text).map_err(|e| err(origin, e))?;
            serde_json::to_value(table).map_err(|e| err(origin, e))?
        }
    };
    let obj = generic.as_object().ok_or_else(|| err(origin, "a project file must be a table / JSON object"))?;
    let declared = match obj.get("format_version") {
        None => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| err(origin, "format_version must be a whole number (the current format is 1)"))?,
        ),
    };
    let version = declared.unwrap_or(1);
    if version > CURRENT_FORMAT_VERSION {
        return Err(err(
            origin,
            format_args!(
                "this project uses format_version {version}, but this MyFonty understands up to {CURRENT_FORMAT_VERSION}. \
                 It was saved by a newer MyFonty: please upgrade MyFonty to open it"
            ),
        ));
    }
    let mut cfg: Config = if version == CURRENT_FORMAT_VERSION {
        // Deserialising the text itself keeps line / column information in TOML errors.
        match format {
            ProjectFormat::Json => serde_json::from_str(text).map_err(|e| err(origin, e))?,
            ProjectFormat::Toml => toml::from_str(text).map_err(|e| err(origin, e))?,
        }
    } else {
        let mut migrated = generic;
        migrate(&mut migrated, version).map_err(|e| err(origin, e))?;
        serde_json::from_value(migrated).map_err(|e| err(origin, e))?
    };
    cfg.format_version = CURRENT_FORMAT_VERSION;
    cfg.generator = None; // informational only
    Ok((cfg, declared))
}

/// Turn the paths of a freshly parsed config into usable ones: `\` separators in relative paths
/// become `/` on non-Windows hosts (so a project written on Windows opens elsewhere), and
/// relative paths are joined onto `base`, the folder of the project file.
fn resolve_paths(cfg: &mut Config, base: &Path) {
    for p in [&mut cfg.input.dir, &mut cfg.output.dir] {
        *p = resolve_one(p, base);
    }
    for dir in cfg.masters.iter_mut().filter_map(|m| m.dir.as_mut()).chain(cfg.italic.dir.iter_mut()) {
        *dir = resolve_one(dir, base);
    }
    for f in cfg.package.license_file.iter_mut().chain(cfg.package.extra.iter_mut()) {
        *f = resolve_one(f, base);
    }
}

fn resolve_one(p: &Path, base: &Path) -> PathBuf {
    let mut p = p.to_path_buf();
    if cfg!(not(windows))
        && let Some(s) = p.to_str()
    {
        // A Windows absolute path (`C:\x`, `\\server\share`) cannot be resolved here; leave it
        // exactly as written so the error message shows what the file says.
        let b = s.as_bytes();
        if (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
            || s.starts_with("\\\\")
        {
            return p;
        }
        if p.is_relative() && s.contains('\\') {
            p = PathBuf::from(s.replace('\\', "/"));
        }
    }
    if p.is_relative() { base.join(p) } else { p }
}

/// Read a project file and report how it was stored.
pub fn read_project(path: &Path) -> Result<LoadedProject> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    let format = ProjectFormat::from_path(path);
    let (mut config, declared_version) = parse_text(path, &text, format)?;
    resolve_paths(&mut config, path.parent().unwrap_or_else(|| Path::new(".")));
    Ok(LoadedProject { config, format, declared_version })
}

/// Load a project file (TOML or JSON by extension), migrating older formats. Relative
/// `input.dir` / `output.dir` are resolved against the file's directory.
pub fn load_config(path: &Path) -> Result<Config> {
    read_project(path).map(|p| p.config)
}

// ---- saving --------------------------------------------------------------------------------------

/// Drop `.` components that `Path::join(".")` leaves behind (`/a/b/.` becomes `/a/b`; an empty
/// result is `.`).
pub fn tidy_path(p: &Path) -> PathBuf {
    let t: PathBuf = p.components().filter(|c| !matches!(c, Component::CurDir)).collect();
    if t.as_os_str().is_empty() && !p.as_os_str().is_empty() { PathBuf::from(".") } else { t }
}

/// `p` relative to `base` when it lives inside it (`.` for `base` itself); otherwise unchanged.
/// Relative results always use `/` separators so files are portable.
fn relativize(p: &Path, base: &Path) -> PathBuf {
    let rel = match p.strip_prefix(base) {
        Ok(rel) if rel.as_os_str().is_empty() => return PathBuf::from("."),
        Ok(rel) => rel,
        Err(_) => p,
    };
    // On Windows `/q/x` (root, no drive) and `C:x` (drive, no root) are neither absolute nor
    // portable-relative: leave anything rooted or drive-qualified exactly as written.
    let anchored = rel.has_root() || rel.components().any(|c| matches!(c, std::path::Component::Prefix(_)));
    if !anchored {
        PathBuf::from(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
    } else {
        rel.to_path_buf()
    }
}

/// The `Config` as it is written to a project file at `path`: version and generator stamped,
/// and `input.dir` / `output.dir` made relative to `path`'s folder when they live inside it.
pub fn config_for_project_file(cfg: &Config, path: &Path) -> Config {
    let base = path.parent().unwrap_or_else(|| Path::new(""));
    let mut c = cfg.clone();
    c.format_version = CURRENT_FORMAT_VERSION;
    c.generator = Some(generator());
    c.input.dir = relativize(&c.input.dir, base);
    c.output.dir = relativize(&c.output.dir, base);
    for dir in c.masters.iter_mut().filter_map(|m| m.dir.as_mut()).chain(c.italic.dir.iter_mut()) {
        *dir = relativize(dir, base);
    }
    for f in c.package.license_file.iter_mut().chain(c.package.extra.iter_mut()) {
        *f = relativize(f, base);
    }
    c
}

/// The exact text [`save_config`] would write to `path`.
pub fn serialize_config(path: &Path, cfg: &Config) -> Result<String> {
    let c = config_for_project_file(cfg, path);
    match ProjectFormat::from_path(path) {
        ProjectFormat::Json => {
            let mut s = serde_json::to_string_pretty(&c).map_err(|e| Error::Config(e.to_string()))?;
            s.push('\n');
            Ok(s)
        }
        ProjectFormat::Toml => {
            let body = toml::to_string_pretty(&c).map_err(|e| Error::Config(e.to_string()))?;
            Ok(format!(
                "# MyFonty project file. Relative paths are resolved against this file's folder.\n\
                 # MyFonty rewrites this file when it saves (comments are not kept); see docs/PROJECT-FILE.md.\n{body}"
            ))
        }
    }
}

/// Save `cfg` as a project file at `path` (TOML or JSON by extension), atomically.
/// Stamps `format_version` and `generator`, keeps paths inside the project folder relative.
pub fn save_config(path: &Path, cfg: &Config) -> Result<()> {
    let text = serialize_config(path, cfg)?;
    write_atomic(path, text.as_bytes())
}

/// Write `bytes` to `path` through a temporary file in the same folder and a rename, so a crash
/// or full disk never leaves a half-written project. A symlinked `path` is written through.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let target = if path.is_symlink() {
        std::fs::canonicalize(path).map_err(|e| Error::io(path, e))?
    } else {
        path.to_path_buf()
    };
    let dir = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = target.file_name().ok_or_else(|| err(path, "not a file path"))?;
    let mut tmp_name = OsString::from(".");
    tmp_name.push(name);
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(tmp_name);
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(&target) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, &target)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io(path, e)
    })
}

// ---- convert / migrate ---------------------------------------------------------------------------

/// Read the project `from` and write it to `to` in the format `to`'s extension asks for
/// (TOML <-> JSON). Paths are re-based onto `to`'s folder. The result is always in the current
/// format version.
pub fn convert_project(from: &Path, to: &Path) -> Result<()> {
    let cfg = load_config(from)?;
    save_config(to, &cfg)
}

/// What [`migrate_project`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationOutcome {
    /// `format_version` the file declared (`1` when the key was missing).
    pub from_version: u32,
    pub to_version: u32,
    /// False when the file was already current and was left alone.
    pub rewritten: bool,
    /// Copy of the original, when the file was rewritten.
    pub backup: Option<PathBuf>,
}

fn backup_path(path: &Path) -> PathBuf {
    let mut first = path.as_os_str().to_os_string();
    first.push(".bak");
    let first = PathBuf::from(first);
    if !first.exists() {
        return first;
    }
    (1..)
        .map(|n| {
            let mut s = first.as_os_str().to_os_string();
            s.push(format!(".{n}"));
            PathBuf::from(s)
        })
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Rewrite `path` in the current format version, keeping the original as `<file>.bak`
/// (`.bak.1`, ... when that exists). A file that declares the current version is not touched.
pub fn migrate_project(path: &Path) -> Result<MigrationOutcome> {
    let loaded = read_project(path)?;
    let from_version = loaded.declared_version.unwrap_or(1);
    if !loaded.needs_migration() {
        return Ok(MigrationOutcome {
            from_version,
            to_version: CURRENT_FORMAT_VERSION,
            rewritten: false,
            backup: None,
        });
    }
    let backup = backup_path(path);
    std::fs::copy(path, &backup).map_err(|e| Error::io(&backup, e))?;
    save_config(path, &loaded.config)?;
    Ok(MigrationOutcome { from_version, to_version: CURRENT_FORMAT_VERSION, rewritten: true, backup: Some(backup) })
}

// ---- version write-back --------------------------------------------------------------------------

/// Set `names.version` in the project file at `path` and nothing else. TOML files are edited in
/// place, so comments and layout survive; if that is not possible (or the result does not read
/// back as expected) the file is rewritten with [`save_config`]. JSON files are always rewritten.
pub fn update_project_version(path: &Path, new_version: &str) -> Result<()> {
    if !is_font_version(new_version) {
        return Err(Error::Config(format!("`{new_version}` is not a Major.Minor font version")));
    }
    if ProjectFormat::from_path(path) == ProjectFormat::Toml {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
        if let Some(edited) = set_toml_names_version(&text, new_version) {
            let ok = parse_text(path, &edited, ProjectFormat::Toml).is_ok_and(|(c, _)| c.names.version == new_version);
            if ok {
                return write_atomic(path, edited.as_bytes());
            }
        }
    }
    let mut cfg = load_config(path)?;
    cfg.names.version = new_version.to_string();
    save_config(path, &cfg)
}

/// Replace the value of `version = "..."` inside the `[names]` table, keeping everything else.
fn set_toml_names_version(text: &str, new_version: &str) -> Option<String> {
    let mut in_names = false;
    let mut out = String::with_capacity(text.len() + 8);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with('[') {
            in_names = t.trim_end().split('#').next().map(str::trim_end) == Some("[names]");
        } else if in_names
            && !done
            && let Some(rest) = t.strip_prefix("version")
            && let Some(value) = rest.trim_start().strip_prefix('=')
        {
            let indent = &line[..line.len() - t.len()];
            let value = value.trim_start();
            let quote = value.chars().next().filter(|q| *q == '"' || *q == '\'')?;
            let close = value[1..].find(quote)? + 1; // versions have no escapes worth handling
            if quote == '"' && value[1..close].contains('\\') {
                return None;
            }
            out.push_str(indent);
            out.push_str(&format!("version = \"{new_version}\"{}", &value[close + 1..]));
            done = true;
            continue;
        }
        out.push_str(line);
    }
    done.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_model::{
        BumpKind, CornerStyle, Format, GlyphOverride, InstanceConfig, MasterConfig, ScaleMode, SynthConfig,
    };
    use tempfile::TempDir;

    fn dir() -> TempDir {
        tempfile::tempdir().unwrap()
    }

    /// A config that exercises every kind of field: overrides, enums, options, paths.
    fn rich(base: &Path) -> Config {
        let mut c = Config::default();
        c.input.dir = base.join("svgs");
        c.output.dir = base.join("out/fonts");
        c.input.recursive = true;
        c.names.family = "Round Trip".into();
        c.names.postscript_name = Some("Round-Trip".into());
        c.names.copyright = "Copyright \"quoted\" \u{a9} 2026".into();
        c.names.description = "line one\nline two".into();
        c.metrics.scale = ScaleMode::Fixed(1.5);
        c.metrics.space_width = Some(300);
        c.metrics.frame_baseline = 0.75;
        c.output.formats = [Format::Ttf, Format::Woff2, Format::Svg].into();
        c.output.timestamp = Some(1_700_000_000);
        c.output.bump_version = BumpKind::Minor;
        c.glyphs.insert(
            "U+0067".into(),
            GlyphOverride { bottom: Some(-24.5), align: Some("top-xheight".into()), ..Default::default() },
        );
        c.glyphs.insert(
            "logo".into(),
            GlyphOverride { ignore: true, unicode: Some("U+E000".into()), ..Default::default() },
        );
        c.strict = true;
        c.masters = vec![
            MasterConfig { name: "Light".into(), weight: 300, dir: Some(base.join("light")), grow: None },
            MasterConfig { name: "Heavy".into(), weight: 800, dir: None, grow: Some(12.5) },
        ];
        c.instances = vec![InstanceConfig { name: "Medium".into(), weight: 500 }];
        c.variable.static_instances = false;
        c.synthesis =
            SynthConfig { strength: 1.5, contrast: Some(0.4), corners: CornerStyle::Round, ..Default::default() };
        c
    }

    #[test]
    fn extension_decides_the_format() {
        for (p, f) in [
            ("a.toml", ProjectFormat::Toml),
            ("a.json", ProjectFormat::Json),
            ("a.MYFONTY", ProjectFormat::Json),
            ("a.JSON", ProjectFormat::Json),
            ("a", ProjectFormat::Toml),
            ("a.txt", ProjectFormat::Toml),
        ] {
            assert_eq!(ProjectFormat::from_path(Path::new(p)), f, "{p}");
        }
        assert!(
            is_project_file(Path::new("x/Proj.MyFonty"))
                && is_project_file(Path::new("a.toml"))
                && !is_project_file(Path::new("a.txt"))
        );
    }

    #[test]
    fn roundtrip_toml_and_json_keeps_everything() {
        let d = dir();
        let base = d.path();
        for name in ["p.toml", "p.json", "p.myfonty"] {
            let cfg = rich(base);
            let file = base.join(name);
            save_config(&file, &cfg).unwrap();
            let back = read_project(&file).unwrap();
            assert_eq!(back.config, cfg, "{name}");
            assert_eq!(back.declared_version, Some(1));
            assert!(!back.needs_migration());
            assert_eq!(back.format, ProjectFormat::from_path(&file));
        }
    }

    #[test]
    fn saved_files_use_relative_paths_inside_the_project_folder() {
        let d = dir();
        let base = d.path();
        let file = base.join("p.toml");
        save_config(&file, &rich(base)).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("dir = \"svgs\"") && text.contains("dir = \"out/fonts\""), "{text}");
        assert!(!text.contains(base.to_str().unwrap()), "no absolute project path may leak: {text}");
        assert!(text.contains("format_version = 1") && text.contains("generator = \"myfonty "), "{text}");

        // Outside the folder stays absolute; the folder itself is ".".
        let mut cfg = rich(base);
        cfg.input.dir = base.to_path_buf();
        // An absolute path on every platform (a bare "/x" has no drive on Windows).
        let elsewhere = if cfg!(windows) { "C:/somewhere/else/dist" } else { "/somewhere/else/dist" };
        cfg.output.dir = PathBuf::from(elsewhere);
        let file = base.join("q.json");
        save_config(&file, &cfg).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["input"]["dir"], ".");
        assert_eq!(v["output"]["dir"], elsewhere);
        assert_eq!(load_config(&file).unwrap().output.dir, PathBuf::from(elsewhere));
    }

    #[test]
    fn moving_the_project_folder_keeps_it_working() {
        let d = dir();
        let a = d.path().join("a");
        let b = d.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        save_config(&a.join("myfonty.toml"), &rich(&a)).unwrap();
        std::fs::rename(&a, &b).unwrap();
        let moved = load_config(&b.join("myfonty.toml")).unwrap();
        assert_eq!(moved.input.dir, b.join("svgs"));
        assert_eq!(moved.output.dir, b.join("out/fonts"));
    }

    #[test]
    fn relative_paths_resolve_against_the_file_folder() {
        let d = dir();
        let f = d.path().join("proj.toml");
        std::fs::write(&f, "[input]\ndir = \"glyphs/caps\"\n[output]\ndir = \"../dist\"\n").unwrap();
        let c = load_config(&f).unwrap();
        assert_eq!(c.input.dir, d.path().join("glyphs/caps"));
        assert_eq!(c.output.dir, d.path().join("../dist"));
    }

    #[test]
    fn windows_style_relative_paths_load_everywhere() {
        let d = dir();
        let f = d.path().join("win.toml");
        std::fs::write(&f, "[input]\ndir = \"..\\\\glyphs\\\\caps\"\n[output]\ndir = \"out\\\\fonts\"\n").unwrap();
        let c = load_config(&f).unwrap();
        if cfg!(windows) {
            assert!(c.input.dir.ends_with("caps"));
        } else {
            assert_eq!(c.input.dir, d.path().join("../glyphs/caps"));
            assert_eq!(c.output.dir, d.path().join("out/fonts"));
        }
        // JSON spells the backslash with an escape.
        let j = d.path().join("win.json");
        std::fs::write(&j, r#"{"input": {"dir": "svgs\\sub"}}"#).unwrap();
        let c = load_config(&j).unwrap();
        assert!(c.input.dir.ends_with(if cfg!(windows) { "sub" } else { "svgs/sub" }));
        // Absolute Windows paths are left exactly as written.
        std::fs::write(&j, r#"{"input": {"dir": "C:\\Users\\me\\glyphs"}}"#).unwrap();
        let c = load_config(&j).unwrap();
        if cfg!(not(windows)) {
            assert_eq!(c.input.dir, PathBuf::from("C:\\Users\\me\\glyphs"));
        }
    }

    #[test]
    fn saved_relative_paths_never_contain_backslashes() {
        let base = Path::new("/p");
        let p = relativize(&base.join("a").join("b"), base);
        assert_eq!(p, PathBuf::from("a/b"));
        assert_eq!(relativize(base, base), PathBuf::from("."));
        assert_eq!(relativize(Path::new("/q/x"), base), PathBuf::from("/q/x"));
        assert_eq!(relativize(Path::new("rel/x"), Path::new("")), PathBuf::from("rel/x"));
    }

    #[test]
    fn tidy_path_drops_current_dir_components() {
        assert_eq!(tidy_path(Path::new("/a/b/./dist")), PathBuf::from("/a/b/dist"));
        assert_eq!(tidy_path(Path::new("/a/b/.")), PathBuf::from("/a/b"));
        assert_eq!(tidy_path(Path::new("./x")), PathBuf::from("x"));
        assert_eq!(tidy_path(Path::new(".")), PathBuf::from("."));
        assert_eq!(tidy_path(Path::new("")), PathBuf::new());
    }

    #[test]
    fn missing_version_is_version_one_and_stamping_sets_it() {
        let d = dir();
        let f = d.path().join("old.toml");
        std::fs::write(&f, "[names]\nfamily = \"Old\"\n").unwrap();
        let p = read_project(&f).unwrap();
        assert_eq!(p.declared_version, None);
        assert!(p.needs_migration(), "an unstamped file is stamped by `project migrate`");
        assert_eq!(p.config.format_version, 1);
        assert_eq!(p.config.generator, None);
        let out = migrate_project(&f).unwrap();
        assert!(out.rewritten && out.from_version == 1);
        assert!(std::fs::read_to_string(&f).unwrap().contains("format_version = 1"));
        assert_eq!(std::fs::read_to_string(f.with_extension("toml.bak")).unwrap(), "[names]\nfamily = \"Old\"\n");
        // now current: nothing to do, no new backup
        let again = migrate_project(&f).unwrap();
        assert!(!again.rewritten && again.backup.is_none());
        assert!(!d.path().join("old.toml.bak.1").exists());
    }

    #[test]
    fn generator_is_ignored_on_load_and_written_on_save() {
        let d = dir();
        let f = d.path().join("g.json");
        std::fs::write(&f, r#"{"format_version": 1, "generator": "someone else 9", "names": {"family": "G"}}"#)
            .unwrap();
        assert_eq!(load_config(&f).unwrap().generator, None);
        let mut cfg = load_config(&f).unwrap();
        cfg.generator = Some("bogus".into());
        save_config(&f, &cfg).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["generator"], generator().as_str());
        assert_eq!(v["format_version"], 1);
    }

    #[test]
    fn newer_format_versions_are_refused_with_advice() {
        let d = dir();
        for (name, text) in [("n.toml", "format_version = 2\n"), ("n.json", r#"{"format_version": 99}"#)] {
            let f = d.path().join(name);
            std::fs::write(&f, text).unwrap();
            let e = load_config(&f).unwrap_err().to_string();
            assert!(e.contains("upgrade MyFonty") && e.contains("format_version") && e.contains(name), "{e}");
        }
    }

    #[test]
    fn bad_version_values_and_shapes_are_errors_naming_the_file() {
        let d = dir();
        for (name, text) in [
            ("a.toml", "format_version = \"1\"\n"),
            ("b.json", r#"{"format_version": -1}"#),
            ("c.json", "[1]"),
            ("d.json", "{"),
            ("e.toml", "= nope"),
        ] {
            let f = d.path().join(name);
            std::fs::write(&f, text).unwrap();
            let e = load_config(&f).unwrap_err();
            assert!(matches!(e, Error::Config(_)), "{name}: {e}");
            assert!(e.to_string().contains(name), "{e}");
        }
        assert!(matches!(load_config(&d.path().join("missing.toml")), Err(Error::Io { .. })));
    }

    #[test]
    fn unknown_keys_name_the_key_and_the_file() {
        let d = dir();
        let t = d.path().join("typo.toml");
        std::fs::write(&t, "[names]\nfamly = \"X\"\n").unwrap();
        let e = load_config(&t).unwrap_err().to_string();
        assert!(e.contains("famly") && e.contains("typo.toml") && e.contains("line 2"), "{e}");
        let j = d.path().join("typo.json");
        std::fs::write(&j, r#"{"output": {"bump_versions": "patch"}}"#).unwrap();
        let e = load_config(&j).unwrap_err().to_string();
        assert!(e.contains("bump_versions") && e.contains("typo.json"), "{e}");
        let t = d.path().join("top.toml");
        std::fs::write(&t, "frobnicate = true\n").unwrap();
        assert!(load_config(&t).unwrap_err().to_string().contains("frobnicate"));
    }

    #[test]
    fn partial_files_use_defaults_in_both_formats() {
        let d = dir();
        let t = d.path().join("p.toml");
        let j = d.path().join("p.json");
        std::fs::write(&t, "[names]\nfamily = \"P\"\n").unwrap();
        std::fs::write(&j, r#"{"names": {"family": "P"}}"#).unwrap();
        let (a, b) = (load_config(&t).unwrap(), load_config(&j).unwrap());
        assert_eq!(a.metrics, Config::default().metrics);
        assert_eq!(a.output.bump_version, BumpKind::None);
        assert_eq!(a.input.dir, d.path().join(""));
        assert_eq!(a, b);
    }

    fn fake_v0_to_v1(v: &mut Value) -> Result<()> {
        // v0 used `name` for what v1 calls `names.family`.
        let obj = v.as_object_mut().unwrap();
        if let Some(name) = obj.remove("name") {
            obj.insert("names".into(), serde_json::json!({ "family": name }));
        }
        Ok(())
    }

    fn fake_v1_to_v2(v: &mut Value) -> Result<()> {
        v.as_object_mut().unwrap().insert("strict".into(), Value::Bool(true));
        Ok(())
    }

    #[test]
    fn migration_chain_runs_in_order_and_stamps_each_step() {
        let chain: &[(u32, MigrationFn)] = &[(0, fake_v0_to_v1), (1, fake_v1_to_v2)];
        let mut v = serde_json::json!({"format_version": 0, "name": "Old Name"});
        migrate_with(&mut v, 0, 2, chain).unwrap();
        assert_eq!(v["names"]["family"], "Old Name");
        assert_eq!(v["strict"], true);
        assert_eq!(v["format_version"], 2);
        // starting later skips earlier steps
        let mut v = serde_json::json!({"name": "kept"});
        migrate_with(&mut v, 1, 2, chain).unwrap();
        assert_eq!(v["name"], "kept");
        assert_eq!(v["format_version"], 2);
        // nothing to do at the target
        let mut v = serde_json::json!({"a": 1});
        migrate_with(&mut v, 2, 2, chain).unwrap();
        assert_eq!(v, serde_json::json!({"a": 1}));
    }

    #[test]
    fn missing_migration_steps_are_reported() {
        let mut v = serde_json::json!({});
        let e = migrate_with(&mut v, 0, 1, &[]).unwrap_err().to_string();
        assert!(e.contains("no migration from format_version 0"), "{e}");
        // the built-in chain: version 0 never existed
        let d = dir();
        let f = d.path().join("zero.toml");
        std::fs::write(&f, "format_version = 0\n").unwrap();
        let e = load_config(&f).unwrap_err().to_string();
        assert!(e.contains("no migration") && e.contains("zero.toml"), "{e}");
    }

    #[test]
    fn migrate_project_keeps_numbered_backups() {
        let d = dir();
        let f = d.path().join("m.json");
        std::fs::write(&f, r#"{"names": {"family": "M"}}"#).unwrap();
        let first = migrate_project(&f).unwrap();
        assert_eq!(first.backup.as_deref(), Some(d.path().join("m.json.bak").as_path()));
        // un-stamp again and migrate once more: the first backup survives
        std::fs::write(&f, r#"{"names": {"family": "M2"}}"#).unwrap();
        let second = migrate_project(&f).unwrap();
        assert_eq!(second.backup.as_deref(), Some(d.path().join("m.json.bak.1").as_path()));
        assert!(std::fs::read_to_string(d.path().join("m.json.bak")).unwrap().contains("\"M\""));
        assert_eq!(load_config(&f).unwrap().names.family, "M2");
    }

    #[test]
    fn convert_between_formats_preserves_the_config_and_rebases_paths() {
        let d = dir();
        let a = d.path().join("a");
        let b = d.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let cfg = rich(&a);
        save_config(&a.join("p.toml"), &cfg).unwrap();
        convert_project(&a.join("p.toml"), &b.join("p.json")).unwrap();
        let converted = load_config(&b.join("p.json")).unwrap();
        // the paths still point at the same folders, now written relative to b (`../a/...` is outside b, so absolute)
        assert_eq!(converted, cfg);
        let text = std::fs::read_to_string(b.join("p.json")).unwrap();
        assert!(text.trim_start().starts_with('{'));
        // and back
        convert_project(&b.join("p.json"), &a.join("q.toml")).unwrap();
        assert_eq!(load_config(&a.join("q.toml")).unwrap(), cfg);
        // same-folder conversion produces relative paths
        convert_project(&a.join("p.toml"), &a.join("p.json")).unwrap();
        assert!(std::fs::read_to_string(a.join("p.json")).unwrap().contains("\"dir\": \"svgs\""));
    }

    #[test]
    fn atomic_save_replaces_the_file_and_leaves_no_temp_files() {
        let d = dir();
        let f = d.path().join("atomic.toml");
        std::fs::write(&f, "old contents").unwrap();
        save_config(&f, &Config::default()).unwrap();
        assert!(std::fs::read_to_string(&f).unwrap().contains("format_version"));
        let names: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["atomic.toml"], "no temp file may remain");
        // a failing save (target folder missing) reports an I/O error and leaves nothing behind
        let missing = d.path().join("nope/x.toml");
        assert!(matches!(save_config(&missing, &Config::default()), Err(Error::Io { .. })));
        assert!(!d.path().join("nope").exists());
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_keeps_the_link() {
        let d = dir();
        let real = d.path().join("real.toml");
        let link = d.path().join("link.toml");
        std::fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save_config(&link, &Config::default()).unwrap();
        assert!(link.is_symlink());
        assert!(std::fs::read_to_string(&real).unwrap().contains("format_version"));
    }

    #[test]
    fn update_version_edits_toml_in_place_and_keeps_comments() {
        let d = dir();
        let f = d.path().join("v.toml");
        let src = "# my project\n[input]\ndir = \".\"\n\n[names]\n# keep me\nfamily = \"V\"\nversion = \"1.000\"   # bumped by CI\ncopyright = \"x\"\n\n[output]\ndir = \"dist\"\n";
        std::fs::write(&f, src).unwrap();
        update_project_version(&f, "1.001").unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert_eq!(text, src.replace("version = \"1.000\"", "version = \"1.001\""));
        assert_eq!(load_config(&f).unwrap().names.version, "1.001");
    }

    #[test]
    fn update_version_falls_back_to_a_full_rewrite() {
        let d = dir();
        // no version key present
        let f = d.path().join("nov.toml");
        std::fs::write(&f, "[names]\nfamily = \"V\"\n").unwrap();
        update_project_version(&f, "2.000").unwrap();
        let c = load_config(&f).unwrap();
        assert_eq!((c.names.family.as_str(), c.names.version.as_str()), ("V", "2.000"));
        // `version` under a different table is not touched by the in-place edit
        let g = d.path().join("other.toml");
        std::fs::write(&g, "[web]\nurl_prefix = \"/f/\"\n[names]\nfamily = \"W\"\n").unwrap();
        update_project_version(&g, "3.001").unwrap();
        assert_eq!(load_config(&g).unwrap().names.version, "3.001");
        assert_eq!(load_config(&g).unwrap().web.url_prefix, "/f/");
        // JSON
        let j = d.path().join("v.json");
        save_config(&j, &rich(d.path())).unwrap();
        update_project_version(&j, "1.011").unwrap();
        let mut want = rich(d.path());
        want.names.version = "1.011".into();
        assert_eq!(load_config(&j).unwrap(), want);
        // refuses nonsense and quotes
        assert!(update_project_version(&f, "1.0\"; evil").is_err());
        assert!(update_project_version(&f, "latest").is_err());
    }

    #[test]
    fn toml_version_line_editor_is_precise() {
        let s = "[names]\nversion = '1.000'\n";
        assert_eq!(set_toml_names_version(s, "1.001").unwrap(), "[names]\nversion = \"1.001\"\n");
        let s = "[names.other]\nversion = \"9\"\n[names]\n  version=\"1.0\" # c\n";
        assert_eq!(
            set_toml_names_version(s, "1.1").unwrap(),
            "[names.other]\nversion = \"9\"\n[names]\n  version = \"1.1\" # c\n"
        );
        assert!(set_toml_names_version("[input]\nversion = \"1\"\n", "2.0").is_none());
        assert!(set_toml_names_version("[names]\nversion = 1.5\n", "2.0").is_none(), "non-strings fall back");
        assert!(set_toml_names_version("[names]\nversion_note = \"x\"\n", "2.0").is_none());
    }

    /// The golden files pin the exact bytes a default project is saved as. Regenerate with
    /// `MYFONTY_BLESS=1 cargo test -p myfonty-core golden`.
    #[test]
    fn golden_default_project_files() {
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
        let d = dir();
        for name in ["default.toml", "default.json"] {
            let f = d.path().join(name);
            save_config(&f, &Config::default()).unwrap();
            let got = std::fs::read_to_string(&f).unwrap().replace(env!("CARGO_PKG_VERSION"), "<VERSION>");
            let want_path = golden.join(name);
            if std::env::var_os("MYFONTY_BLESS").is_some() {
                std::fs::create_dir_all(&golden).unwrap();
                std::fs::write(&want_path, &got).unwrap();
            }
            let want = std::fs::read_to_string(&want_path)
                .unwrap_or_else(|e| panic!("{}: {e} (run with MYFONTY_BLESS=1)", want_path.display()));
            assert_eq!(
                got, want,
                "{name} changed; if intended, bump format_version rules in docs/PROJECT-FILE.md and re-bless"
            );
            // and the golden text loads back to the default config
            let reload = want.replace("<VERSION>", env!("CARGO_PKG_VERSION"));
            std::fs::write(&f, reload).unwrap();
            let mut expect = Config::default();
            expect.input.dir = d.path().join("");
            expect.output.dir = d.path().join("dist");
            assert_eq!(load_config(&f).unwrap(), expect);
        }
    }
}
