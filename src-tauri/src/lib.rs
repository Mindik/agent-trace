use agent_trace_core::monitor::{Detail, Monitor, NodeMetrics, Snapshot};
use std::sync::{Arc, Mutex};
use tauri::State;

type Store = Arc<Mutex<Monitor>>;

async fn query<T: Send + 'static>(
    state: State<'_, Store>,
    read: impl FnOnce(&mut Monitor) -> T + Send + 'static,
) -> Result<T, &'static str> {
    let monitor = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = monitor.lock().map_err(|_| "unavailable")?;
        Ok(read(&mut guard))
    })
    .await
    .map_err(|_| "unavailable")?
}

#[tauri::command]
async fn snapshot(
    state: State<'_, Store>,
    disabled: Vec<String>,
    force: bool,
    previous: Option<u64>,
) -> Result<Option<Snapshot>, &'static str> {
    query(state, move |monitor| {
        let result = monitor.refresh(&disabled, force);
        (previous != Some(result.revision)).then(|| result.clone())
    })
    .await
}

#[tauri::command]
async fn detail(
    state: State<'_, Store>,
    key: String,
    before: Option<i64>,
) -> Result<Option<Detail>, &'static str> {
    query(state, move |monitor| monitor.detail(&key, before)).await
}

#[tauri::command]
async fn metrics(
    state: State<'_, Store>,
    keys: Vec<String>,
) -> Result<std::collections::HashMap<String, NodeMetrics>, &'static str> {
    query(state, move |monitor| monitor.metrics(&keys)).await
}

pub fn app(monitor: Monitor) -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .manage(Arc::new(Mutex::new(monitor)))
        .invoke_handler(tauri::generate_handler![snapshot, detail, metrics])
}
