//! MyFonty desktop: Tauri commands that only delegate to `myfonty-core` and serialise the result.
//! No font logic lives here (see docs/ARCHITECTURE.md, "DRY rules").

mod dto;
mod menu;
mod project;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use dto::{ScanView, UiError, UiResult};
use myfonty_core::{BuildReport, Config, Diagnostic, Preview, ProgressEvent};
use project::ProjectInfo;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// Window-level state the Rust side needs (close guard, single build at a time).
#[derive(Default)]
struct AppState {
    dirty: AtomicBool,
    building: AtomicBool,
}

/// Clears the `building` flag even if the build panics or returns early.
struct BuildGuard<'a>(&'a AtomicBool);
impl<'a> BuildGuard<'a> {
    fn acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_ok().then_some(Self(flag))
    }
}
impl Drop for BuildGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Run core work off the UI thread.
async fn blocking<T, F>(f: F) -> UiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> myfonty_core::Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| UiError::new("other", format!("background task failed: {e}")))?
        .map_err(Into::into)
}

// ---- configuration & projects --------------------------------------------------------------

#[tauri::command]
fn get_default_config() -> Config {
    Config::default()
}

#[tauri::command]
fn open_folder(dir: String) -> UiResult<ProjectInfo> {
    Ok(project::open_folder(&PathBuf::from(dir))?)
}

#[tauri::command]
fn load_config_file(path: String) -> UiResult<ProjectInfo> {
    Ok(project::open_project(&PathBuf::from(path))?)
}

#[tauri::command]
fn save_config_file(path: String, config: Config) -> UiResult<String> {
    let path = PathBuf::from(path);
    project::save_project(&config, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

/// `dir` | `file` | `missing` (used to route drag-and-dropped paths).
#[tauri::command]
fn path_kind(path: String) -> &'static str {
    let p = PathBuf::from(path);
    if p.is_dir() {
        "dir"
    } else if p.is_file() {
        "file"
    } else {
        "missing"
    }
}

// ---- core calls ----------------------------------------------------------------------------

#[tauri::command]
async fn scan_folder(config: Config) -> UiResult<ScanView> {
    blocking(move || myfonty_core::scan(&config).map(ScanView::from)).await
}

#[tauri::command]
async fn preview_folder(config: Config) -> UiResult<Preview> {
    blocking(move || myfonty_core::preview(&config)).await
}

#[tauri::command]
async fn build_font(window: WebviewWindow, state: State<'_, AppState>, config: Config) -> UiResult<BuildReport> {
    let _guard =
        BuildGuard::acquire(&state.building).ok_or_else(|| UiError::new("busy", "A build is already running."))?;
    blocking(move || {
        let sink = move |e: ProgressEvent| {
            let _ = window.emit("progress", e);
        };
        myfonty_core::build(&config, &sink)
    })
    .await
}

#[tauri::command]
async fn validate_font(path: String) -> UiResult<Vec<Diagnostic>> {
    blocking(move || myfonty_core::validate_file(&PathBuf::from(path))).await
}

/// Raw bytes (an `ArrayBuffer` in JS) for the live tester's `FontFace`.
#[tauri::command]
fn read_font_bytes(path: String) -> UiResult<Response> {
    let path = PathBuf::from(path);
    project::check_font_path(&path)?;
    let bytes = std::fs::read(&path).map_err(|e| myfonty_core::Error::io(&path, e))?;
    Ok(Response::new(bytes))
}

// ---- OS integration -------------------------------------------------------------------------

#[tauri::command]
fn reveal_in_file_manager(app: AppHandle, path: String) -> UiResult<()> {
    let p = PathBuf::from(&path);
    let opener = app.opener();
    let res = if p.is_dir() { opener.open_path(path, None::<&str>) } else { opener.reveal_item_in_dir(&p) };
    res.map_err(|e| UiError::new("io", e.to_string()))
}

#[tauri::command]
async fn pick_folder(app: AppHandle, title: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file();
        if let Some(t) = title {
            d = d.set_title(t);
        }
        d.blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_project_file(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Open MyFonty project")
            .add_filter("MyFonty project", &["toml", "json"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_save_project(app: AppHandle, directory: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app
            .dialog()
            .file()
            .set_title("Save MyFonty project")
            .set_file_name(project::PROJECT_FILE)
            .add_filter("MyFonty project", &["toml"]);
        if let Some(dir) = directory.filter(|d| !d.is_empty()) {
            d = d.set_directory(dir);
        }
        d.blocking_save_file().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

/// Title (project name + dirty marker) and the flag the close guard reads.
#[tauri::command]
fn set_document_state(window: WebviewWindow, state: State<'_, AppState>, title: String, dirty: bool) {
    state.dirty.store(dirty, Ordering::Release);
    let _ = window.set_title(&title);
}

/// Quit without the unsaved-changes guard (the UI has already asked).
#[tauri::command]
fn quit_app(app: AppHandle, state: State<'_, AppState>) {
    state.dirty.store(false, Ordering::Release);
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(AppState::default())
        .setup(|app| {
            let menu = menu::build(app.handle())?;
            app.set_menu(menu)?;
            Ok(())
        })
        .on_menu_event(|app, event| menu::forward(app, &event.id().0))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.dirty.load(Ordering::Acquire) {
                    api.prevent_close();
                    let _ = window.emit("close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_default_config,
            open_folder,
            load_config_file,
            save_config_file,
            path_kind,
            scan_folder,
            preview_folder,
            build_font,
            validate_font,
            read_font_bytes,
            reveal_in_file_manager,
            pick_folder,
            pick_project_file,
            pick_save_project,
            set_document_state,
            quit_app,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MyFonty");
}

#[cfg(test)]
mod e2e {
    use super::*;

    /// End-to-end smoke test against a real SVG folder, the same calls the UI makes.
    /// `MYFONTY_SAMPLE_DIR=/path/to/svgs cargo test -- --ignored e2e_sample_folder`
    /// Set `MYFONTY_DUMP_DIR` to also write the JSON the UI receives (handy for UI fixtures).
    #[test]
    #[ignore = "needs MYFONTY_SAMPLE_DIR"]
    fn e2e_sample_folder() {
        let dir = PathBuf::from(std::env::var("MYFONTY_SAMPLE_DIR").expect("MYFONTY_SAMPLE_DIR"));
        let out = std::env::temp_dir().join(format!("myfonty-desktop-e2e-{}", std::process::id()));
        let info = project::open_folder(&dir).unwrap();
        let mut cfg = info.config;
        cfg.output.dir = out.clone();

        let scan = ScanView::from(myfonty_core::scan(&cfg).unwrap());
        assert!(!scan.entries.is_empty());
        let preview = myfonty_core::preview(&cfg).unwrap();
        assert!(preview.glyphs.iter().any(|g| !g.generated && !g.path_d.is_empty()));
        let report = myfonty_core::build(&cfg, &myfonty_core::NullSink).unwrap();
        for a in &report.artifacts {
            assert!(out.join(&a.file_name).is_file(), "{} missing", a.file_name);
        }
        let ttf = out.join(
            report.artifacts.iter().find(|a| a.format == Some(myfonty_core::Format::Ttf)).unwrap().file_name.clone(),
        );
        project::check_font_path(&ttf).unwrap();
        let diags = myfonty_core::validate_file(&ttf).unwrap();

        if let Ok(d) = std::env::var("MYFONTY_DUMP_DIR") {
            let d = PathBuf::from(d);
            std::fs::create_dir_all(&d).unwrap();
            let w = |n: &str, v: serde_json::Value| std::fs::write(d.join(n), serde_json::to_vec(&v).unwrap()).unwrap();
            w("config.json", serde_json::to_value(&cfg).unwrap());
            w("scan.json", serde_json::to_value(&scan).unwrap());
            w("preview.json", serde_json::to_value(&preview).unwrap());
            w("report.json", serde_json::to_value(&report).unwrap());
            w("validation.json", serde_json::to_value(&diags).unwrap());
            std::fs::copy(&ttf, d.join("font.ttf")).unwrap();
        }
        eprintln!("glyphs={} artifacts={} validation={}", preview.glyphs.len(), report.artifacts.len(), diags.len());
        let _ = std::fs::remove_dir_all(&out);
    }
}
