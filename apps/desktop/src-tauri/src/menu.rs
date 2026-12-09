//! Native menu. Custom items only emit `menu` events with their id; the UI decides what to do.
//! Edit/Window/Quit items are predefined so copy/paste, minimise etc. behave natively.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Wry};

pub const EVENT: &str = "menu";

fn item(app: &AppHandle, id: &str, text: &str, accel: &str) -> tauri::Result<tauri::menu::MenuItem<Wry>> {
    let b = MenuItemBuilder::with_id(id, text);
    if accel.is_empty() { b.build(app) } else { b.accelerator(accel).build(app) }
}

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);

    #[cfg(target_os = "macos")]
    {
        let app_menu = SubmenuBuilder::new(app, "MyFonty")
            .about(None)
            .separator()
            .services()
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit()
            .build()?;
        menu = menu.item(&app_menu);
    }

    let file = SubmenuBuilder::new(app, "File")
        .item(&item(app, "open-folder", "Open Folder\u{2026}", "CmdOrCtrl+Shift+O")?)
        .item(&item(app, "open-project", "Open Project\u{2026}", "CmdOrCtrl+O")?)
        .separator()
        .item(&item(app, "save", "Save Project", "CmdOrCtrl+S")?)
        .item(&item(app, "save-as", "Save Project As\u{2026}", "CmdOrCtrl+Shift+S")?)
        .separator()
        .item(&item(app, "close-project", "Close Project", "")?)
        .item(&PredefinedMenuItem::close_window(app, None)?);
    #[cfg(not(target_os = "macos"))]
    let file = file.separator().quit();

    let edit = SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all();

    let view = SubmenuBuilder::new(app, "View")
        .item(&item(app, "view-glyphs", "Glyphs", "CmdOrCtrl+1")?)
        .item(&item(app, "view-settings", "Settings", "CmdOrCtrl+2")?)
        .item(&item(app, "view-build", "Build", "CmdOrCtrl+3")?)
        .item(&item(app, "view-test", "Test", "CmdOrCtrl+4")?)
        .separator()
        .item(&item(app, "toggle-diagnostics", "Show or Hide Diagnostics", "CmdOrCtrl+Shift+D")?)
        .separator()
        .fullscreen();

    let project = SubmenuBuilder::new(app, "Font")
        .item(&item(app, "build", "Build Font", "CmdOrCtrl+B")?)
        .item(&item(app, "refresh", "Refresh Preview", "CmdOrCtrl+R")?)
        .separator()
        .item(&item(app, "reveal-output", "Show Output Folder", "CmdOrCtrl+Shift+R")?);

    let window = SubmenuBuilder::new(app, "Window").minimize().maximize();
    let help =
        SubmenuBuilder::new(app, "Help").item(&item(app, "help-shortcuts", "Keyboard Shortcuts", "CmdOrCtrl+/")?);

    menu = menu
        .item(&file.build()?)
        .item(&edit.build()?)
        .item(&view.build()?)
        .item(&project.build()?)
        .item(&window.build()?)
        .item(&help.build()?);
    menu.build()
}

pub fn forward(app: &AppHandle, id: &str) {
    let _ = app.emit(EVENT, id.to_string());
}
