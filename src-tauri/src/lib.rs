mod picker;
mod profiles;

use agent_trace_core::monitor::{Detail, NodeMetrics, Snapshot};
use profiles::{Change, Registry, Selection};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Manager, State, WebviewWindow};

type Picker = dyn Fn(&WebviewWindow) -> Result<Option<PathBuf>, &'static str> + Send + Sync;

pub struct Desktop {
    directory: PathBuf,
    local_receipts: bool,
    picker: Arc<Picker>,
    choosing: tauri::async_runtime::Mutex<()>,
    registry: Arc<Mutex<Option<Registry>>>,
}

impl Desktop {
    /// An embedded viewer can supply its own folder chooser and isolated settings.
    pub fn isolated(
        directory: PathBuf,
        picker: impl Fn(&WebviewWindow) -> Result<Option<PathBuf>, &'static str> + Send + Sync + 'static,
    ) -> Self {
        Self {
            directory,
            picker: Arc::new(picker),
            local_receipts: false,
            choosing: tauri::async_runtime::Mutex::new(()),
            registry: Arc::new(Mutex::new(None)),
        }
    }

    async fn query<T: Send + 'static>(
        &self,
        read: impl FnOnce(&mut Registry) -> Result<T, &'static str> + Send + 'static,
    ) -> Result<T, &'static str> {
        let store = self.registry.clone();
        let directory = self.directory.clone();
        let receipts = self.local_receipts;
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = store.lock().map_err(|_| "unavailable")?;
            let registry = match guard.as_mut() {
                Some(registry) => registry,
                None => guard.insert(Registry::open(&directory, receipts)?),
            };
            read(registry)
        })
        .await
        .map_err(|_| "unavailable")?
    }
}

#[tauri::command]
async fn pick_profile(
    window: WebviewWindow,
    state: State<'_, Desktop>,
) -> Result<Option<Selection>, &'static str> {
    let _guard = state.choosing.try_lock().map_err(|_| "picker")?;
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    let picker = state.picker.clone();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = tx.try_send(picker(&parent));
        })
        .map_err(|_| "picker")?;

    // No monitor lock is held while the user is in the system dialog.
    let Some(directory) = rx.recv().await.ok_or("picker")?? else {
        return Ok(None);
    };
    state
        .query(move |registry| registry.select(directory).map(Some))
        .await
}

#[tauri::command]
async fn discard_profile(state: State<'_, Desktop>) -> Result<(), &'static str> {
    state
        .query(|registry| {
            registry.discard();
            Ok(())
        })
        .await
}

#[tauri::command]
async fn update_profile(
    state: State<'_, Desktop>,
    change: Change,
) -> Result<Snapshot, &'static str> {
    state.query(move |registry| registry.update(change)).await
}

#[tauri::command]
async fn snapshot(
    state: State<'_, Desktop>,
    force: bool,
    previous: Option<u64>,
) -> Result<Option<Snapshot>, &'static str> {
    state
        .query(move |registry| registry.snapshot(force, previous))
        .await
}

#[tauri::command]
async fn detail(
    state: State<'_, Desktop>,
    key: String,
    before: Option<i64>,
) -> Result<Option<Detail>, &'static str> {
    state
        .query(move |registry| Ok(registry.current()?.detail(&key, before)))
        .await
}

#[tauri::command]
async fn metrics(
    state: State<'_, Desktop>,
    keys: Vec<String>,
) -> Result<std::collections::HashMap<String, NodeMetrics>, &'static str> {
    state
        .query(move |registry| Ok(registry.current()?.metrics(&keys)))
        .await
}

pub fn app() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .setup(|app| {
            let mut desktop = Desktop::isolated(app.path().app_config_dir()?, picker::choose);
            desktop.local_receipts = true;
            app.manage(desktop);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            detail,
            metrics,
            pick_profile,
            discard_profile,
            update_profile
        ])
}
