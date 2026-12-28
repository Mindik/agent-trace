//! Run on the Tauri main thread. Show hidden folders such as ~/.codex.
use std::path::PathBuf;
use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
pub fn choose(_: &WebviewWindow) -> Result<Option<PathBuf>, &'static str> {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{MainThreadMarker, NSURL};

    let panel = NSOpenPanel::openPanel(MainThreadMarker::new().ok_or("picker")?);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(false);
    panel.setShowsHiddenFiles(true);
    if let Some(home) = std::env::home_dir().and_then(NSURL::from_directory_path) {
        panel.setDirectoryURL(Some(&home));
    }

    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }
    panel
        .URL()
        .and_then(|url| url.to_file_path())
        .map(Some)
        .ok_or("picker")
}

#[cfg(target_os = "linux")]
pub fn choose(window: &WebviewWindow) -> Result<Option<PathBuf>, &'static str> {
    use gtk::{prelude::*, FileChooserAction, FileChooserNative, ResponseType};

    let parent = window.gtk_window().map_err(|_| "picker")?;
    let dialog = FileChooserNative::new(
        Some("Codex"),
        Some(&parent),
        FileChooserAction::SelectFolder,
        None,
        None,
    );
    dialog.set_local_only(true);
    dialog.set_select_multiple(false);
    dialog.set_create_folders(false);
    dialog.set_show_hidden(true);
    if let Some(home) = std::env::home_dir() {
        dialog.set_current_folder(home);
    }

    if dialog.run() != ResponseType::Accept {
        return Ok(None);
    }
    dialog.filename().map(Some).ok_or("picker")
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn choose(_: &WebviewWindow) -> Result<Option<PathBuf>, &'static str> {
    Err("picker")
}
