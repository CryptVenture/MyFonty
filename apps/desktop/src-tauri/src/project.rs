//! Pure helpers around project files and paths (no Tauri types, easy to test).

use std::path::{Component, Path, PathBuf};

use myfonty_core::{Config, Error, Result};
use serde::Serialize;

pub const PROJECT_FILE: &str = "myfonty.toml";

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

/// Drop `.` components that `Path::join(".")` leaves behind.
pub fn tidy(p: &Path) -> PathBuf {
    p.components().filter(|c| !matches!(c, Component::CurDir)).collect()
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
    cfg
}

/// Open a folder: use its `myfonty.toml` when present, otherwise a fresh config.
pub fn open_folder(dir: &Path) -> Result<ProjectInfo> {
    if !dir.is_dir() {
        return Err(Error::Config(format!("{} is not a folder", dir.display())));
    }
    let project = dir.join(PROJECT_FILE);
    if project.is_file() {
        return open_project(&project);
    }
    Ok(ProjectInfo { config: config_for_folder(dir), project_path: None, name: family_from_dir(dir) })
}

pub fn open_project(path: &Path) -> Result<ProjectInfo> {
    let mut config = myfonty_core::load_config(path)?;
    config.input.dir = tidy(&config.input.dir);
    config.output.dir = tidy(&config.output.dir);
    let name = if config.names.family.is_empty() {
        family_from_dir(path.parent().unwrap_or(path))
    } else {
        config.names.family.clone()
    };
    Ok(ProjectInfo { config, project_path: Some(path.to_string_lossy().into_owned()), name })
}

/// Paths inside the project folder are stored relative so projects can be moved or shared.
fn relativize(p: &Path, base: &Path) -> PathBuf {
    match p.strip_prefix(base) {
        Ok(rel) if rel.as_os_str().is_empty() => PathBuf::from("."),
        Ok(rel) => rel.to_path_buf(),
        Err(_) => p.to_path_buf(),
    }
}

/// Serialise to TOML for `path`, with in-folder paths made relative to it.
pub fn to_project_toml(cfg: &Config, path: &Path) -> Result<String> {
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut cfg = cfg.clone();
    cfg.input.dir = relativize(&cfg.input.dir, base);
    cfg.output.dir = relativize(&cfg.output.dir, base);
    let body = toml::to_string_pretty(&cfg).map_err(|e| Error::Config(e.to_string()))?;
    Ok(format!("# MyFonty project. Relative paths are resolved against this file's folder.\n{body}"))
}

pub fn save_project(cfg: &Config, path: &Path) -> Result<()> {
    let text = to_project_toml(cfg, path)?;
    std::fs::write(path, text).map_err(|e| Error::io(path, e))
}

/// Only built fonts of a sane size may be read back (the UI loads them into a `FontFace`).
pub fn check_font_path(path: &Path) -> Result<()> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if !FONT_EXTENSIONS.contains(&ext.as_str()) {
        return Err(Error::Config(format!("{} is not a ttf/otf/woff/woff2 file", path.display())));
    }
    let len = std::fs::metadata(path).map_err(|e| Error::io(path, e))?.len();
    if len > MAX_FONT_BYTES {
        return Err(Error::Config(format!("{} is too large to preview ({len} bytes)", path.display())));
    }
    Ok(())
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

    #[test]
    fn crate_version_matches_workspace() {
        let root: toml::Table = include_str!("../../../../Cargo.toml").parse().unwrap();
        let ws = root["workspace"]["package"]["version"].as_str().unwrap();
        assert_eq!(ws, env!("CARGO_PKG_VERSION"), "bump apps/desktop/src-tauri/Cargo.toml with the workspace version");
    }
}
