//! Pure helpers around project files and paths (no Tauri types, easy to test).

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use myfonty_core::{Config, Error, Result};
use serde::Serialize;

pub use myfonty_core::DEFAULT_PROJECT_FILE as PROJECT_FILE;

/// Extensions offered by the open dialog (every project format).
pub const PICKER_EXTENSIONS: [&str; 3] = ["toml", "json", "myfonty"];

/// Largest font file `read_font_bytes` will hand to the webview.
pub const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

/// What the UI gets when a folder or project file is opened.
#[derive(Debug, Serialize)]
pub struct ProjectInfo {
    pub config: Config,
    /// The `myfonty.toml` this config came from / will save to, if any.
    pub project_path: Option<String>,
    /// Display name for the title bar and recents.
    pub name: String,
}

/// A sensible family name from a folder name: `my glyphs` -> `my glyphs` (names may contain spaces),
/// but never empty.
pub fn family_from_dir(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "MyFont".into())
}

/// Fresh config for a bare folder of SVGs.
pub fn config_for_folder(dir: &Path) -> Config {
    let mut cfg = Config::default();
    cfg.input.dir = dir.to_path_buf();
    cfg.output.dir = dir.join("dist");
    cfg.names.family = family_from_dir(dir);
    // A new project makes the whole weight family unless the designer lists their own weights.
    cfg.synthesis.auto_weights = true;
    // Build the family around the weight the drawing really has (style.weight stays as declared).
    cfg.synthesis.detect_weight = true;
    cfg
}

/// Open a folder: use its project file (`myfonty.toml`, else `myfonty.json`) when present,
/// otherwise a fresh config.
pub fn open_folder(dir: &Path) -> Result<ProjectInfo> {
    if !dir.is_dir() {
        return Err(Error::Config(format!("{} is not a folder", dir.display())));
    }
    for name in [PROJECT_FILE, "myfonty.json"] {
        let project = dir.join(name);
        if project.is_file() {
            return open_project(&project);
        }
    }
    Ok(ProjectInfo { config: config_for_folder(dir), project_path: None, name: family_from_dir(dir) })
}

pub fn open_project(path: &Path) -> Result<ProjectInfo> {
    if !is_project_extension(path) {
        return Err(Error::Config(format!("{} is not a .toml, .json or .myfonty project file", path.display())));
    }
    let mut config = myfonty_core::load_config(path)?;
    config.input.dir = tidy(&config.input.dir);
    config.output.dir = tidy(&config.output.dir);
    for dir in config.masters.iter_mut().filter_map(|m| m.dir.as_mut()).chain(config.italic.dir.iter_mut()) {
        *dir = tidy(dir);
    }
    let name = if config.names.family.is_empty() {
        family_from_dir(path.parent().unwrap_or(path))
    } else {
        config.names.family.clone()
    };
    Ok(ProjectInfo { config, project_path: Some(path.to_string_lossy().into_owned()), name })
}

/// Project files are `.toml`, `.json` or `.myfonty`; nothing else is ever read or written as a project.
pub fn is_project_extension(path: &Path) -> bool {
    myfonty_core::is_project_file(path)
}

pub use myfonty_core::tidy_path as tidy;

/// Save through core: format by extension, in-folder paths relative, atomic write.
pub fn save_project(cfg: &Config, path: &Path) -> Result<()> {
    if !is_project_extension(path) {
        return Err(Error::Config(format!("{} is not a .toml, .json or .myfonty project file", path.display())));
    }
    myfonty_core::save_config(path, cfg)
}

/// Make a path chosen in the save dialog a project file name: unknown or missing extensions
/// become `.toml`.
pub fn with_project_extension(path: PathBuf) -> PathBuf {
    if is_project_extension(&path) {
        return path;
    }
    let mut os = path.into_os_string();
    os.push(".toml");
    PathBuf::from(os)
}

/// Only built fonts of a sane size may be read back (the UI loads them into a `FontFace`).
pub fn check_font_path(path: &Path) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if !FONT_EXTENSIONS.contains(&ext.as_str()) {
        return Err(Error::Config(format!("{} is not a ttf/otf/woff/woff2 file", path.display())));
    }
    let meta = std::fs::metadata(path).map_err(|e| Error::io(path, e))?;
    if !meta.is_file() {
        return Err(Error::Config(format!("{} is not a regular file", path.display())));
    }
    if meta.len() > MAX_FONT_BYTES {
        return Err(Error::Config(format!("{} is too large to preview ({} bytes)", path.display(), meta.len())));
    }
    Ok(())
}

/// Read a (previously authorised) font file; the size cap is enforced on the bytes actually read.
pub fn read_font(path: &Path) -> Result<Vec<u8>> {
    check_font_path(path)?;
    let file = std::fs::File::open(path).map_err(|e| Error::io(path, e))?;
    let mut bytes = Vec::new();
    file.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes).map_err(|e| Error::io(path, e))?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Err(Error::Config(format!("{} is too large to preview", path.display())));
    }
    Ok(bytes)
}

/// `dir` | `file` | `missing`, for routing dropped paths. Relative paths are never trusted.
pub fn path_kind(path: &Path) -> &'static str {
    if !path.is_absolute() {
        return "missing";
    }
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => "dir",
        Ok(m) if m.is_file() => "file",
        _ => "missing",
    }
}

/// A folder is opened with the OS "open" action only when that cannot launch anything: package
/// directories (`Foo.app`, `Bar.bundle`, ...) are revealed in their parent instead of opened.
pub fn open_as_folder(dir: &Path) -> bool {
    dir.is_dir() && dir.extension().is_none()
}

/// Canonical form of a path that may not exist yet (its folder must).
fn canonical_target(path: &Path) -> std::io::Result<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path);
    }
    let name = path.file_name().filter(|n| *n != "..").ok_or_else(|| std::io::Error::other("no file name"))?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    Ok(std::fs::canonicalize(parent)?.join(name))
}

/// Paths the webview may ask the Rust side to touch. Everything is canonicalised (symlinks and
/// `..` resolved) before it is compared, and roots are registered only by trusted events: a
/// finished build, an opened project, a folder or save location picked in a native dialog.
#[derive(Debug, Default)]
pub struct Trust {
    /// Build output folders: fonts may be read from (and validated in) these.
    font_roots: BTreeSet<PathBuf>,
    /// Folders the file manager may be pointed at (superset of `font_roots`: also input folders).
    reveal_roots: BTreeSet<PathBuf>,
    /// Project files the UI may overwrite.
    save_targets: BTreeSet<PathBuf>,
    /// Files the packaging may read (licence file, extras): picked in the native file dialog or
    /// inside the folder of an opened project file.
    read_files: BTreeSet<PathBuf>,
}

impl Trust {
    fn canonical_dir(dir: &Path) -> Option<PathBuf> {
        let c = std::fs::canonicalize(dir).ok()?;
        // A filesystem root would trust everything.
        (c.is_dir() && c.parent().is_some()).then_some(c)
    }

    /// A folder builds write to (after a successful build, or the output folder of an opened project).
    pub fn trust_output_dir(&mut self, dir: &Path) {
        if let Some(c) = Self::canonical_dir(dir) {
            self.reveal_roots.insert(c.clone());
            self.font_roots.insert(c);
        }
    }

    /// A folder the user chose (input folder, picked folder): may be shown in the file manager.
    pub fn trust_reveal_dir(&mut self, dir: &Path) {
        if let Some(c) = Self::canonical_dir(dir) {
            self.reveal_roots.insert(c);
        }
    }

    /// A project file that was opened or chosen in the save dialog.
    pub fn trust_save_target(&mut self, path: &Path) {
        if !is_project_extension(path) {
            return;
        }
        if let Ok(c) = canonical_target(path) {
            self.save_targets.insert(c);
        }
    }

    /// A file the user picked in the native dialog: packaging may read it.
    pub fn trust_read_file(&mut self, path: &Path) {
        if let Ok(c) = std::fs::canonicalize(path) {
            self.read_files.insert(c);
        }
    }

    /// Refuse a configuration whose licence file or extra files did not come from the file dialog
    /// or the project file: the webview cannot make the app read an arbitrary path.
    pub fn authorize_package_inputs(&self, cfg: &Config) -> Result<()> {
        let files = cfg.package.license_file.iter().chain(cfg.package.extra.iter());
        for f in files {
            let ok = std::fs::canonicalize(f).is_ok_and(|c| self.read_files.contains(&c));
            if !ok {
                return Err(Error::Config(format!(
                    "{} was not chosen in this app or found inside the project folder; pick it again with Choose...",
                    f.display()
                )));
            }
        }
        Ok(())
    }

    /// Trust everything an opened project refers to.
    ///
    /// A project file may come from someone else, so the files it asks packaging to read (licence
    /// file, extras) are trusted only when they live inside the project's own folder. Anything
    /// elsewhere, such as `~/.ssh/id_rsa`, has to be picked again in the file dialog.
    pub fn trust_project(&mut self, info: &ProjectInfo) {
        let home = info
            .project_path
            .as_deref()
            .and_then(|p| Path::new(p).parent())
            .and_then(|d| std::fs::canonicalize(d).ok())
            .filter(|d| d.parent().is_some());
        if let Some(home) = home {
            let files = info.config.package.license_file.iter().chain(info.config.package.extra.iter());
            for f in files {
                if std::fs::canonicalize(f).is_ok_and(|c| c.starts_with(&home)) {
                    self.trust_read_file(f);
                }
            }
        }
        self.trust_output_dir(&info.config.output.dir);
        self.trust_reveal_dir(&info.config.input.dir);
        // Weight folders of a multi-weight project are project folders too.
        // So is the folder of drawn italic glyphs.
        for dir in info.config.masters.iter().filter_map(|m| m.dir.as_deref()).chain(info.config.italic.dir.as_deref())
        {
            self.trust_reveal_dir(dir);
        }
        if let Some(p) = &info.project_path {
            self.trust_save_target(Path::new(p));
        }
    }

    fn within(roots: &BTreeSet<PathBuf>, canon: &Path) -> bool {
        roots.iter().any(|r| canon.starts_with(r))
    }

    /// Canonical path of a font file the UI may read: a regular ttf/otf/woff/woff2 of sane size
    /// that really lives (after symlink resolution) inside a known output folder.
    pub fn authorize_font(&self, path: &Path) -> Result<PathBuf> {
        let canon = std::fs::canonicalize(path).map_err(|e| Error::io(path, e))?;
        if !Self::within(&self.font_roots, &canon) {
            return Err(Error::Config(format!(
                "{} is not inside a folder this app has built into; build first or open the project",
                path.display()
            )));
        }
        check_font_path(&canon)?;
        Ok(canon)
    }

    /// An existing file or folder inside a known project / output folder.
    pub fn authorize_reveal(&self, path: &Path) -> Result<PathBuf> {
        let canon = std::fs::canonicalize(path).map_err(|e| Error::io(path, e))?;
        if !Self::within(&self.reveal_roots, &canon) {
            return Err(Error::Config(format!("{} is outside the open project's folders", path.display())));
        }
        Ok(canon)
    }

    /// The project file the UI may write: only one that was opened or picked with the save dialog.
    pub fn authorize_save(&self, path: &Path) -> Result<PathBuf> {
        if !is_project_extension(path) {
            return Err(Error::Config(format!("{} is not a .toml, .json or .myfonty project file", path.display())));
        }
        let canon = canonical_target(path).map_err(|e| Error::io(path, e))?;
        // Exact match on canonical forms, no case folding of our own: `canonicalize` yields the
        // on-disk spelling (Windows, macOS) for anything that exists, and a not-yet-existing file
        // is its canonical parent plus the name as written. A spelling that differs from the picked
        // one therefore fails closed instead of being guessed equal. The stored path is returned.
        let Some(trusted) = self.save_targets.get(&canon) else {
            return Err(Error::Config(format!(
                "{} was not opened or chosen in the save dialog; use Save As",
                path.display()
            )));
        };
        Ok(trusted.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myfonty_core::{GlyphOverride, ScaleMode};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("myfonty-desktop-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn tidy_removes_curdir() {
        assert_eq!(tidy(Path::new("/a/b/./dist")), PathBuf::from("/a/b/dist"));
        assert_eq!(tidy(Path::new("/a/b/.")), PathBuf::from("/a/b"));
    }

    #[test]
    fn folder_config_defaults() {
        let cfg = config_for_folder(Path::new("/x/WebVentures"));
        assert_eq!(cfg.names.family, "WebVentures");
        assert_eq!(cfg.output.dir, PathBuf::from("/x/WebVentures/dist"));
        assert_eq!(family_from_dir(Path::new("/")), "MyFont");
    }

    #[test]
    fn project_roundtrip_keeps_overrides_and_relative_paths() {
        let dir = scratch("roundtrip");
        let svgs = dir.join("svgs");
        std::fs::create_dir_all(&svgs).unwrap();
        let mut cfg = config_for_folder(&svgs);
        cfg.output.dir = dir.join("out");
        cfg.metrics.scale = ScaleMode::Fixed(1.5);
        cfg.glyphs.insert(
            "U+0067".into(),
            GlyphOverride { bottom: Some(24.5), align: Some("top-xheight".into()), ..Default::default() },
        );
        cfg.glyphs.insert("logo".into(), GlyphOverride { ignore: true, ..Default::default() });

        let file = dir.join(PROJECT_FILE);
        save_project(&cfg, &file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("dir = \"svgs\""), "{text}");
        assert!(text.contains("dir = \"out\""), "{text}");

        let back = open_project(&file).unwrap();
        assert_eq!(back.config, cfg);
        assert_eq!(back.project_path.as_deref(), Some(file.to_string_lossy().as_ref()));

        // Opening the folder picks the project file up.
        let via_folder = open_folder(&dir).unwrap();
        assert_eq!(via_folder.config, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn master_folders_roundtrip_relative_and_are_trusted_with_the_project() {
        use myfonty_core::MasterConfig;
        let dir = scratch("masters");
        let (svgs, bold) = (dir.join("Regular"), dir.join("Bold"));
        std::fs::create_dir_all(&svgs).unwrap();
        std::fs::create_dir_all(&bold).unwrap();
        let mut cfg = config_for_folder(&svgs);
        cfg.output.dir = dir.join("out");
        cfg.masters = vec![
            MasterConfig { name: "Bold".into(), weight: 700, dir: Some(bold.clone()), grow: None },
            MasterConfig { name: "Light".into(), weight: 300, dir: None, grow: Some(-8.0) },
        ];
        let file = dir.join(PROJECT_FILE);
        save_project(&cfg, &file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("dir = \"Bold\""), "{text}");
        let back = open_project(&file).unwrap();
        assert_eq!(back.config, cfg);
        let mut t = Trust::default();
        t.trust_project(&back);
        assert!(t.authorize_reveal(&bold).is_ok(), "master folders are project folders");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn italic_folder_roundtrips_relative_and_is_trusted_with_the_project() {
        let dir = scratch("italic");
        let (svgs, italic) = (dir.join("Upright"), dir.join("Italic"));
        std::fs::create_dir_all(&svgs).unwrap();
        std::fs::create_dir_all(&italic).unwrap();
        let mut cfg = config_for_folder(&svgs);
        cfg.output.dir = dir.join("out");
        cfg.italic.enabled = true;
        cfg.italic.angle = 9.5;
        cfg.italic.dir = Some(italic.clone());
        let file = dir.join(PROJECT_FILE);
        save_project(&cfg, &file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("[italic]") && text.contains("dir = \"Italic\""), "{text}");
        let back = open_project(&file).unwrap();
        assert_eq!(back.config, cfg);
        let mut t = Trust::default();
        t.trust_project(&back);
        assert!(t.authorize_reveal(&italic).is_ok(), "the italic folder is a project folder");
        // a folder only a project file names, outside the project, is not trusted before the project is opened
        let other = Trust::default();
        assert!(other.authorize_reveal(&italic).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_at_input_root_roundtrips() {
        let dir = scratch("root");
        let mut cfg = config_for_folder(&dir);
        cfg.output.dir = dir.clone();
        let file = dir.join(PROJECT_FILE);
        save_project(&cfg, &file).unwrap();
        assert_eq!(open_project(&file).unwrap().config, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_folder_without_project_uses_fresh_config() {
        let dir = scratch("fresh");
        let info = open_folder(&dir).unwrap();
        assert!(info.project_path.is_none());
        assert_eq!(info.config.input.dir, dir);
        assert!(open_folder(&dir.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn font_path_checks() {
        let dir = scratch("fonts");
        let ok = dir.join("A.ttf");
        std::fs::write(&ok, b"x").unwrap();
        assert!(check_font_path(&ok).is_ok());
        let txt = dir.join("a.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(check_font_path(&txt).is_err());
        assert!(check_font_path(&dir.join("missing.woff2")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn trusted(out: &Path) -> Trust {
        let mut t = Trust::default();
        t.trust_output_dir(out);
        t
    }

    #[test]
    fn fonts_are_readable_only_inside_known_output_dirs() {
        let dir = scratch("trust-fonts");
        let out = dir.join("dist");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("A.ttf"), b"font").unwrap();
        std::fs::write(out.join("notes.txt"), b"x").unwrap();
        let secret = dir.join("secret.ttf");
        std::fs::write(&secret, b"outside").unwrap();
        let t = trusted(&out);

        assert_eq!(t.authorize_font(&out.join("A.ttf")).unwrap(), std::fs::canonicalize(out.join("A.ttf")).unwrap());
        // wrong extension, outside the folder, missing, a folder
        assert!(t.authorize_font(&out.join("notes.txt")).is_err());
        assert!(t.authorize_font(&secret).is_err());
        assert!(t.authorize_font(&out.join("missing.ttf")).is_err());
        assert!(t.authorize_font(&out).is_err());
        // `..` that climbs out of the folder is resolved before the comparison
        assert!(t.authorize_font(&out.join("../secret.ttf")).is_err());
        // a sibling folder that merely shares the name prefix is not inside
        let sibling = dir.join("dist-evil");
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(sibling.join("B.ttf"), b"x").unwrap();
        assert!(t.authorize_font(&sibling.join("B.ttf")).is_err());
        // nothing is trusted before a build / open
        assert!(Trust::default().authorize_font(&out.join("A.ttf")).is_err());
        assert_eq!(read_font(&out.join("A.ttf")).unwrap(), b"font");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_smuggle_files_into_the_trusted_folder() {
        let dir = scratch("trust-symlink");
        let out = dir.join("dist");
        std::fs::create_dir_all(&out).unwrap();
        let outside = dir.join("outside.ttf");
        std::fs::write(&outside, b"outside").unwrap();
        std::os::unix::fs::symlink(&outside, out.join("link.ttf")).unwrap();
        // a symlink to a file that is not a font, named like one
        let passwd = dir.join("passwd");
        std::fs::write(&passwd, b"root:x").unwrap();
        std::os::unix::fs::symlink(&passwd, out.join("fake.ttf")).unwrap();
        // a symlinked directory that points out of the root
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("C.ttf"), b"x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, out.join("sub")).unwrap();

        let t = trusted(&out);
        assert!(t.authorize_font(&out.join("link.ttf")).is_err());
        assert!(t.authorize_font(&out.join("fake.ttf")).is_err());
        assert!(t.authorize_font(&out.join("sub/C.ttf")).is_err());
        assert!(t.authorize_reveal(&out.join("sub")).is_err());
        // the root itself may be a symlink (macOS /var -> /private/var): it is canonicalised
        let alias = dir.join("alias");
        std::os::unix::fs::symlink(&out, &alias).unwrap();
        std::fs::write(out.join("D.ttf"), b"x").unwrap();
        assert!(t.authorize_font(&alias.join("D.ttf")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filesystem_roots_are_never_trusted() {
        let mut t = Trust::default();
        t.trust_output_dir(Path::new("/"));
        t.trust_reveal_dir(Path::new("/"));
        assert!(t.font_roots.is_empty() && t.reveal_roots.is_empty());
        t.trust_output_dir(&std::env::temp_dir().join("definitely-missing-dir"));
        assert!(t.font_roots.is_empty());
    }

    #[test]
    fn an_opened_project_only_trusts_package_files_inside_its_own_folder() {
        let dir = scratch("trust-package-files");
        let (proj, elsewhere) = (dir.join("proj"), dir.join("elsewhere"));
        for d in [&proj, &elsewhere] {
            std::fs::create_dir_all(d).unwrap();
        }
        let (own, foreign) = (proj.join("OFL.txt"), elsewhere.join("secret.txt"));
        std::fs::write(&own, b"licence").unwrap();
        std::fs::write(&foreign, b"private").unwrap();
        let mut cfg = config_for_folder(&proj);
        cfg.package.license_file = Some(own.clone());
        cfg.package.extra = vec![foreign.clone(), proj.join("../elsewhere/secret.txt")];
        let info = ProjectInfo {
            config: cfg.clone(),
            project_path: Some(proj.join("font.myfonty").to_string_lossy().into_owned()),
            name: "x".into(),
        };
        let mut t = Trust::default();
        t.trust_project(&info);
        let mut only_own = cfg.clone();
        only_own.package.extra.clear();
        assert!(t.authorize_package_inputs(&only_own).is_ok());
        assert!(t.authorize_package_inputs(&cfg).is_err());
        // an unsaved project has no folder to vouch for its files
        let mut t = Trust::default();
        t.trust_project(&ProjectInfo { project_path: None, ..info });
        assert!(t.authorize_package_inputs(&only_own).is_err());
        // a file the user picks in the dialog is always fine
        t.trust_read_file(&foreign);
        assert!(t.authorize_package_inputs(&cfg).is_err()); // `own` is still unvouched
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reveal_is_limited_to_project_folders() {
        let dir = scratch("trust-reveal");
        let (input, out, other) = (dir.join("svgs"), dir.join("dist"), dir.join("other"));
        for d in [&input, &out, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(input.join("A.svg"), b"<svg/>").unwrap();
        let mut t = Trust::default();
        let mut cfg = config_for_folder(&input);
        cfg.output.dir = out.clone();
        t.trust_project(&ProjectInfo { config: cfg, project_path: None, name: "x".into() });
        assert!(t.authorize_reveal(&input.join("A.svg")).is_ok());
        assert!(t.authorize_reveal(&out).is_ok());
        assert!(t.authorize_reveal(&other).is_err());
        assert!(t.authorize_reveal(&input.join("../other")).is_err());
        assert!(t.authorize_reveal(&input.join("missing.svg")).is_err());
        // revealing never grants font access to the input folder
        assert!(t.authorize_font(&input.join("A.svg")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_folders_are_revealed_not_opened() {
        let dir = scratch("open-as-folder");
        let plain = dir.join("dist");
        let app = dir.join("Calculator.app");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(dir.join("f.txt"), b"x").unwrap();
        assert!(open_as_folder(&plain));
        assert!(!open_as_folder(&app));
        assert!(!open_as_folder(&dir.join("f.txt")));
        assert!(!open_as_folder(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_is_limited_to_opened_or_picked_project_files() {
        let dir = scratch("trust-save");
        let file = dir.join(PROJECT_FILE);
        let cfg = config_for_folder(&dir);
        save_project(&cfg, &file).unwrap();
        let victim = dir.join("authorized_keys");
        std::fs::write(&victim, b"keep").unwrap();

        let mut t = Trust::default();
        assert!(t.authorize_save(&file).is_err(), "nothing is opened yet");
        t.trust_project(&open_project(&file).unwrap());
        assert!(t.authorize_save(&file).is_ok());
        // `..` is resolved before the comparison, so it can only ever lead to the trusted file itself;
        // Unix refuses a missing `sub` outright, Windows resolves the `..` lexically.
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let via_dotdot = t.authorize_save(&dir.join("./sub/../").join(PROJECT_FILE)).unwrap();
        assert_eq!(via_dotdot, t.authorize_save(&file).unwrap());
        assert!(t.authorize_save(&dir.join("sub/../authorized_keys")).is_err(), "traversal onto an untrusted file");
        assert!(
            t.authorize_save(&dir.join("sub").join("..").join("..").join("myfonty.toml")).is_err(),
            "escapes the project folder"
        );
        assert!(t.authorize_save(&victim).is_err());
        // a path picked in the save dialog (does not exist yet) becomes writable, but only with a project extension
        let fresh = dir.join("new.toml");
        t.trust_save_target(&fresh);
        assert!(t.authorize_save(&fresh).is_ok());
        // other spellings of the trusted files never reach a different file: refused, or the very same path
        for (trusted, variant) in [(&file, dir.join(PROJECT_FILE.to_uppercase())), (&fresh, dir.join("NEW.TOML"))] {
            if let Ok(p) = t.authorize_save(&variant) {
                assert_eq!(p, canonical_target(trusted).unwrap(), "{} resolved elsewhere", variant.display());
            }
        }
        t.trust_save_target(&dir.join("evil.sh"));
        assert!(t.authorize_save(&dir.join("evil.sh")).is_err());
        // the writer itself also refuses foreign extensions
        assert!(save_project(&cfg, &dir.join("x.sh")).is_err());
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_projects_are_saved_as_json_and_reload() {
        let dir = scratch("json-project");
        let mut cfg = config_for_folder(&dir);
        cfg.names.family = "Json Family".into();
        let file = dir.join("project.json");
        save_project(&cfg, &file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.trim_start().starts_with('{'), "{text}");
        assert_eq!(open_project(&file).unwrap().config.names.family, "Json Family");
        // only project files can be opened
        let other = dir.join("secret.pem");
        std::fs::write(&other, b"-----BEGIN").unwrap();
        assert!(open_project(&other).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_kind_routes_dropped_paths() {
        let dir = scratch("kind");
        std::fs::write(dir.join("a.toml"), b"").unwrap();
        assert_eq!(path_kind(&dir), "dir");
        assert_eq!(path_kind(&dir.join("a.toml")), "file");
        assert_eq!(path_kind(&dir.join("nope")), "missing");
        assert_eq!(path_kind(Path::new("relative/path")), "missing");
        assert_eq!(path_kind(Path::new("")), "missing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_fonts_are_refused() {
        let dir = scratch("big-font");
        let f = dir.join("big.ttf");
        let file = std::fs::File::create(&f).unwrap();
        file.set_len(MAX_FONT_BYTES + 1).unwrap(); // sparse
        assert!(check_font_path(&f).is_err());
        assert!(read_font(&f).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_project_formats_open_save_and_are_offered_by_the_dialogs() {
        assert_eq!(PICKER_EXTENSIONS.as_slice(), myfonty_core::PROJECT_EXTENSIONS.as_slice());
        let dir = scratch("formats");
        let mut cfg = config_for_folder(&dir);
        cfg.names.family = "Every Format".into();
        for name in ["a.toml", "b.json", "c.myfonty", "D.JSON"] {
            let f = dir.join(name);
            save_project(&cfg, &f).unwrap();
            let back = open_project(&f).unwrap();
            assert_eq!(back.config, cfg, "{name}");
            assert_eq!(back.name, "Every Format");
        }
        assert!(std::fs::read_to_string(dir.join("c.myfonty")).unwrap().trim_start().starts_with('{'));
        assert!(save_project(&cfg, &dir.join("e.yaml")).is_err());
        assert!(open_project(&dir.join("e.yaml")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_a_folder_finds_a_json_project_too() {
        let dir = scratch("folder-json");
        let mut cfg = config_for_folder(&dir);
        cfg.names.family = "Json Folder".into();
        save_project(&cfg, &dir.join("myfonty.json")).unwrap();
        let info = open_folder(&dir).unwrap();
        assert_eq!(info.config.names.family, "Json Folder");
        assert!(info.project_path.unwrap().ends_with("myfonty.json"));
        // TOML wins when both exist
        cfg.names.family = "Toml Folder".into();
        save_project(&cfg, &dir.join(PROJECT_FILE)).unwrap();
        assert_eq!(open_folder(&dir).unwrap().config.names.family, "Toml Folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_dialog_results_always_get_a_project_extension() {
        for (given, want) in [
            ("/p/my", "/p/my.toml"),
            ("/p/my.toml", "/p/my.toml"),
            ("/p/my.JSON", "/p/my.JSON"),
            ("/p/my.myfonty", "/p/my.myfonty"),
            ("/p/my.font", "/p/my.font.toml"),
        ] {
            assert_eq!(with_project_extension(PathBuf::from(given)), PathBuf::from(want), "{given}");
        }
    }

    #[test]
    fn version_write_back_needs_a_trusted_project_file() {
        let dir = scratch("bump");
        let file = dir.join(PROJECT_FILE);
        let cfg = config_for_folder(&dir);
        save_project(&cfg, &file).unwrap();
        let mut t = Trust::default();
        assert!(t.authorize_save(&file).is_err());
        t.trust_project(&open_project(&file).unwrap());
        let target = t.authorize_save(&file).unwrap();
        myfonty_core::update_project_version(&target, "1.001").unwrap();
        assert_eq!(open_project(&file).unwrap().config.names.version, "1.001");
        assert!(myfonty_core::update_project_version(&target, "bogus").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn metadata_advice_and_bump_are_the_core_ones() {
        let mut cfg = Config::default();
        assert!(myfonty_core::metadata_advice(&cfg).iter().any(|d| d.code == "MF050"));
        cfg.output.bump_version = myfonty_core::BumpKind::Patch;
        assert_eq!(myfonty_core::bump_version("1.000", cfg.output.bump_version).unwrap(), "1.001");
    }

    /// The webview stays locked down: strict CSP and an event-listen-only capability set.
    #[test]
    fn webview_policy_stays_minimal() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let csp = conf["app"]["security"]["csp"].as_str().expect("a CSP must be configured");
        let directives: std::collections::BTreeMap<&str, &str> =
            csp.split(';').filter_map(|d| d.trim().split_once(' ')).collect();
        assert_eq!(directives["default-src"], "'self'");
        assert_eq!(directives["script-src"], "'self'");
        assert_eq!(directives["object-src"], "'none'");
        assert_eq!(directives["base-uri"], "'none'");
        assert_eq!(directives["connect-src"], "ipc: http://ipc.localhost");
        for bad in ["unsafe-inline", "unsafe-eval", "*", "https:", "http:", "ws:", "wss:"] {
            assert!(!csp.split_whitespace().any(|t| t == bad), "CSP must not contain `{bad}`: {csp}");
        }
        assert!(!csp.contains("://") || csp.matches("://").count() == 1, "only the IPC origin may be a URL: {csp}");

        let cap: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let perms: Vec<&str> = cap["permissions"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
        assert_eq!(perms, ["core:event:allow-listen", "core:event:allow-unlisten"]);
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
        assert!(cap.get("remote").is_none(), "no remote origins may use IPC");
    }

    /// Regression: WebKit's `FontFace.family` is already quoted, so wrapping it in quotes again made
    /// the whole `font-family` declaration invalid and the tester showed the system font. The
    /// tester must build the stack from the name it registered, through `fontStack`.
    #[test]
    fn tester_never_requotes_face_family() {
        let tester = include_str!("../../ui/tester.js");
        assert!(!tester.contains(".family"), "tester.js must not read FontFace.family (WebKit quotes it)");
        assert!(tester.contains("fontStack(familyName)"));
        let helper = include_str!("../../ui/fontstack.js");
        assert!(helper.contains("replace(/^\"(.*)\"$/s"), "fontStack must strip an existing pair of quotes");
    }

    #[test]
    fn crate_version_matches_workspace() {
        let root: toml::Table = include_str!("../../../../Cargo.toml").parse().unwrap();
        let ws = root["workspace"]["package"]["version"].as_str().unwrap();
        assert_eq!(ws, env!("CARGO_PKG_VERSION"), "bump apps/desktop/src-tauri/Cargo.toml with the workspace version");
    }
}
