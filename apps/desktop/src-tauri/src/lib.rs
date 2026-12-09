//! MyFonty desktop: Tauri commands that only delegate to `myfonty-core` and serialise the result.
//! No font logic lives here (see docs/ARCHITECTURE.md, "DRY rules").

mod dto;
mod install;
mod menu;
mod project;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dto::{ScanView, UiError, UiResult};
use myfonty_core::{BuildReport, Config, Diagnostic, LicenseOption, Preview, ProgressEvent};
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
    /// Which paths the webview may make the Rust side read, write or reveal.
    trust: Mutex<project::Trust>,
    /// Report of the most recent successful build: the only source the install commands use.
    last_build: Mutex<Option<BuildReport>>,
}

impl AppState {
    fn last_build(&self) -> MutexGuard<'_, Option<BuildReport>> {
        self.last_build.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn trust(&self) -> MutexGuard<'_, project::Trust> {
        self.trust.lock().unwrap_or_else(PoisonError::into_inner)
    }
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
fn open_folder(state: State<'_, AppState>, dir: String) -> UiResult<ProjectInfo> {
    let info = project::open_folder(&PathBuf::from(dir))?;
    state.trust().trust_project(&info);
    Ok(info)
}

#[tauri::command]
fn load_config_file(state: State<'_, AppState>, path: String) -> UiResult<ProjectInfo> {
    let info = project::open_project(&PathBuf::from(path))?;
    state.trust().trust_project(&info);
    Ok(info)
}

/// Writes only to a project file that was opened, or chosen in the native save dialog.
#[tauri::command]
fn save_config_file(state: State<'_, AppState>, path: String, config: Config) -> UiResult<String> {
    let target = state.trust().authorize_save(&PathBuf::from(&path))?;
    project::save_project(&config, &target)?;
    Ok(path)
}

/// `dir` | `file` | `missing` (used to route drag-and-dropped paths).
#[tauri::command]
fn path_kind(path: String) -> &'static str {
    project::path_kind(&PathBuf::from(path))
}

// ---- core calls ----------------------------------------------------------------------------

#[tauri::command]
async fn scan_folder(config: Config) -> UiResult<ScanView> {
    blocking(move || {
        let view = ScanView::from(myfonty_core::scan(&config)?);
        let italic = (config.italic.enabled || config.italic.dir.is_some())
            .then(|| myfonty_core::scan_italic(&config))
            .transpose()?;
        Ok(view.with_masters(myfonty_core::scan_weights(&config)?).with_italic(italic))
    })
    .await
}

/// The weights `synthesis.auto_weights` makes for this project (the core's rule, so the UI never
/// guesses): `{masters, instances, plan}`. `plan` is the full [`myfonty_core::WeightPlanReport`]
/// (measured weight, dropped weights and why); when the glyphs cannot be read yet only the
/// declared-weight family is returned (no `plan`).
#[tauri::command]
async fn standard_weights(config: Config) -> serde_json::Value {
    blocking(move || -> myfonty_core::Result<serde_json::Value> {
        Ok(match myfonty_core::plan_weights(&config, &myfonty_core::NullSink) {
            Ok(plan) => serde_json::json!({ "masters": plan.masters, "instances": plan.instances, "plan": plan }),
            Err(_) => {
                let (masters, instances) = myfonty_core::standard_weight_family(&config);
                serde_json::json!({ "masters": masters, "instances": instances })
            }
        })
    })
    .await
    .unwrap_or_else(|_| serde_json::json!({ "masters": [], "instances": [] }))
}

/// The full weight plan of the project: the weight the base measures, the weights that will be
/// made, and the ones that cannot be made faithfully (with the reason).
#[tauri::command]
async fn plan_weights(config: Config) -> UiResult<myfonty_core::WeightPlanReport> {
    blocking(move || myfonty_core::plan_weights(&config, &myfonty_core::NullSink)).await
}

#[tauri::command]
async fn preview_folder(config: Config) -> UiResult<Preview> {
    blocking(move || myfonty_core::preview(&config)).await
}

/// Glyph outlines at `weight` on the weight axis (`None` = the base master): synthesized and
/// interpolated exactly as a build makes them, so the UI can scrub the weight. Nothing is cached.
#[tauri::command]
async fn preview_weight(config: Config, weight: Option<f32>) -> UiResult<Preview> {
    blocking(move || myfonty_core::preview_weight(&config, weight)).await
}

/// The glyphs of the italic companion at `weight` (`None` = the base weight): drawn where the italic
/// folder has them, slanted elsewhere, exactly as a build makes them. Errors when `italic.enabled` is off.
#[tauri::command]
async fn preview_italic(config: Config, weight: Option<f32>) -> UiResult<Preview> {
    blocking(move || myfonty_core::preview_italic(&config, weight)).await
}

/// The italic settings' rules (default angle, range): the core's numbers, so the UI never guesses.
#[tauri::command]
fn italic_defaults() -> myfonty_core::ItalicDefaults {
    myfonty_core::italic_defaults()
}

/// Measures the lean of the upright glyphs and of the drawn italic folder and suggests `italic.angle`.
#[tauri::command]
async fn detect_italic_lean(config: Config) -> UiResult<myfonty_core::LeanDetection> {
    blocking(move || myfonty_core::detect_italic_lean(&config)).await
}

#[tauri::command]
async fn build_font(window: WebviewWindow, state: State<'_, AppState>, config: Config) -> UiResult<BuildReport> {
    let _guard =
        BuildGuard::acquire(&state.building).ok_or_else(|| UiError::new("busy", "A build is already running."))?;
    state.trust().authorize_package_inputs(&config)?;
    let report = blocking(move || {
        let sink = move |e: ProgressEvent| {
            let _ = window.emit("progress", e);
        };
        let mut report = myfonty_core::build(&config, &sink)?;
        // Only a successful build gets here. The UI applies `new_version` to its project.
        report.new_version = myfonty_core::apply_version_bump(&mut config.clone(), &report);
        Ok(report)
    })
    .await?;
    // The fonts this build wrote may be read back for validation and the live tester.
    state.trust().trust_output_dir(&report.output_dir);
    *state.last_build() = Some(report.clone());
    Ok(report)
}

/// Zips the last build in the output folder without rebuilding (core: `package_existing`).
#[tauri::command]
async fn package_build(state: State<'_, AppState>, config: Config) -> UiResult<BuildReport> {
    state.trust().authorize_package_inputs(&config)?;
    blocking(move || myfonty_core::package_existing(&config)).await
}

/// The licence catalog behind the licence drop-down (single source of truth: `myfonty-core`).
#[tauri::command]
fn license_options() -> Vec<LicenseOption> {
    myfonty_core::license_options()
}

/// The catalog id that `names.license` / `names.license_url` name, or `None` (shown as Custom).
#[tauri::command]
fn recognize_license(license: String, license_url: String) -> Option<String> {
    myfonty_core::recognize_license(&license, &license_url)
}

/// Review of the name-table metadata, for the live chips in the Build view.
#[tauri::command]
fn metadata_advice(config: Config) -> Vec<Diagnostic> {
    myfonty_core::metadata_advice(&config)
}

/// Writes a new `names.version` into the open project file (in place for TOML, so comments
/// survive). Only for a project file that was opened or chosen in the save dialog.
#[tauri::command]
fn update_project_version(state: State<'_, AppState>, path: String, version: String) -> UiResult<()> {
    let target = state.trust().authorize_save(&PathBuf::from(path))?;
    myfonty_core::update_project_version(&target, &version)?;
    Ok(())
}

/// Validates a font inside a known build output folder (see `project::Trust`).
#[tauri::command]
async fn validate_font(state: State<'_, AppState>, path: String) -> UiResult<Vec<Diagnostic>> {
    let canon = state.trust().authorize_font(&PathBuf::from(path))?;
    blocking(move || myfonty_core::validate_file(&canon)).await
}

/// Raw bytes (an `ArrayBuffer` in JS) for the live tester's `FontFace`. Only fonts that live,
/// after symlink and `..` resolution, inside a folder a build wrote to or an opened project uses.
#[tauri::command]
fn read_font_bytes(state: State<'_, AppState>, path: String) -> UiResult<Response> {
    let canon = state.trust().authorize_font(&PathBuf::from(path))?;
    Ok(Response::new(project::read_font(&canon)?))
}

// ---- OS integration -------------------------------------------------------------------------

/// Shows a file or folder of the open project in the OS file manager. Package folders (`.app`)
/// are revealed, never opened, so this cannot launch anything.
#[tauri::command]
fn reveal_in_file_manager(app: AppHandle, state: State<'_, AppState>, path: String) -> UiResult<()> {
    let p = PathBuf::from(&path);
    state.trust().authorize_reveal(&p)?;
    let opener = app.opener();
    let res =
        if project::open_as_folder(&p) { opener.open_path(path, None::<&str>) } else { opener.reveal_item_in_dir(&p) };
    res.map_err(|e| UiError::new("io", e.to_string()))
}

#[tauri::command]
async fn pick_folder(app: AppHandle, title: Option<String>, start: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file();
        if let Some(t) = title {
            d = d.set_title(t);
        }
        // Only a hint for where the dialog opens; it grants nothing.
        if let Some(s) = start.map(std::path::PathBuf::from).filter(|p| p.is_dir()) {
            d = d.set_directory(s);
        }
        let dir = d.blocking_pick_folder().and_then(|p| p.into_path().ok())?;
        // A folder the user picked in the native dialog may be shown in the file manager.
        app.state::<AppState>().trust().trust_reveal_dir(&dir);
        Some(dir.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

/// A file for the package (licence text, extras). Only files picked here may be packaged.
#[tauri::command]
async fn pick_file(app: AppHandle, title: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file();
        if let Some(t) = title {
            d = d.set_title(t);
        }
        let file = d.blocking_pick_file().and_then(|p| p.into_path().ok())?;
        app.state::<AppState>().trust().trust_read_file(&file);
        Some(file.to_string_lossy().into_owned())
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
            .add_filter("MyFonty project", &project::PICKER_EXTENSIONS)
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_save_project(app: AppHandle, directory: Option<String>, file_name: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app
            .dialog()
            .file()
            .set_title("Save MyFonty project")
            .set_file_name(file_name.filter(|n| !n.is_empty()).unwrap_or_else(|| project::PROJECT_FILE.to_string()))
            .add_filter("TOML project (readable, commentable)", &["toml"])
            .add_filter("JSON project", &["json", "myfonty"]);
        if let Some(dir) = directory.filter(|d| !d.is_empty()) {
            d = d.set_directory(dir);
        }
        let file = project::with_project_extension(d.blocking_save_file().and_then(|p| p.into_path().ok())?);
        // The native save dialog is what authorises writing a (new) project file.
        app.state::<AppState>().trust().trust_save_target(&file);
        Some(file.to_string_lossy().into_owned())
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
            preview_weight,
            preview_italic,
            italic_defaults,
            detect_italic_lean,
            standard_weights,
            plan_weights,
            build_font,
            package_build,
            license_options,
            recognize_license,
            metadata_advice,
            update_project_version,
            validate_font,
            read_font_bytes,
            reveal_in_file_manager,
            pick_folder,
            pick_project_file,
            pick_file,
            pick_save_project,
            set_document_state,
            quit_app,
            install::platform_info,
            install::install_fonts,
            install::uninstall_fonts,
            install::install_status,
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
