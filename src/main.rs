// No console window next to the app in the release build.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod model;
mod pack;
mod store;
mod transfer;

use std::path::PathBuf;
use std::rc::Rc;

slint::include_modules!();

/// data.pack beside the program, or WIKITRACKER_PACK for testing.
fn pack_path() -> PathBuf {
    if let Some(path) = std::env::var_os("WIKITRACKER_PACK") {
        return path.into();
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("data.pack")));
    beside.unwrap_or_else(|| "data.pack".into())
}

/// The system's "open" and "save" windows. They run beside the app, which stays drawn.
fn file_windows(ui: &AppWindow) -> app::Picker {
    let weak = ui.as_weak();
    Rc::new(move |pick, chosen| {
        let Some(ui) = weak.upgrade() else { return chosen(None) };
        let dialog = rfd::AsyncFileDialog::new().set_parent(&ui.window().window_handle());
        let progress = |d: rfd::AsyncFileDialog| d.add_filter("Wiki Tracker progress", &["json"]);
        let task = async move {
            let file = match pick {
                app::Pick::SaveProgress(name) => {
                    progress(dialog.set_title("Export progress").set_file_name(name)).save_file().await
                }
                app::Pick::OpenProgress => progress(dialog.set_title("Import progress")).pick_file().await,
                app::Pick::OpenPack => {
                    dialog.set_title("Import data pack").add_filter("Data pack", &["pack"]).pick_file().await
                }
            };
            chosen(file.map(|f| f.path().to_path_buf()));
        };
        // Only fails when there is no event loop, and then nothing could be shown anyway.
        let _ = slint::spawn_local(task);
    })
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    app::start(&ui, pack_path(), store::folder(), file_windows(&ui));
    ui.run()
}
