//! Exercise the real event loop, platform WebView and IPC on synthetic profiles.
//! This executable and its DOM checks are not part of the app bundle.
use agent_trace::Desktop;
use rusqlite::Connection;
use std::{sync::mpsc, thread, time::Duration};
use tauri::{Manager, WebviewWindow};
use tempfile::{tempdir, TempDir};

fn profiles() -> (TempDir, Desktop) {
    let dir = tempdir().unwrap();
    let state = Connection::open(dir.path().join("state_5.sqlite")).unwrap();
    state.execute_batch(
        "CREATE TABLE threads(id TEXT, title TEXT, source TEXT, cwd TEXT,
        created_at_ms INTEGER, updated_at_ms INTEGER, model TEXT, reasoning_effort TEXT);
        INSERT INTO threads VALUES ('one','Native check','vscode','/synthetic',1000,5000,'model-a','low'),
        ('two','Test helper','subagent','/synthetic',2000,3000,'model-b','high'),
        ('three','Other helper','subagent','/synthetic',3000,4000,'model-a','low'),
        ('alpha','Alpha','vscode','/synthetic',1000,4000,'model-a','low'),
        ('old','Older task','vscode','/synthetic',1000,2000,'model-a','low');
        UPDATE threads SET created_at_ms = unixepoch('now')*1000 - 60000 + created_at_ms,
                           updated_at_ms = unixepoch('now')*1000 - 60000 + updated_at_ms;
        CREATE TABLE thread_spawn_edges(parent_thread_id TEXT, child_thread_id TEXT);
        INSERT INTO thread_spawn_edges VALUES ('one','two'),('one','three');"
    ).unwrap();
    let projects = Connection::open(dir.path().join(".codex-global-state.sqlite")).unwrap();
    projects.execute_batch(
        r#"CREATE TABLE settings(scope TEXT, key TEXT, value TEXT, PRIMARY KEY(scope, key));
        INSERT INTO settings VALUES
        ('global','local-projects','{"a":{"id":"a","name":"Atlas"},"b":{"id":"b","name":"Studio"}}'),
        ('global','thread-project-assignments','{"one":{"projectKind":"local","projectId":"a"},
            "two":{"projectKind":"local","projectId":"b"},"alpha":{"projectKind":"local","projectId":"b"}}'),
        ('global','thread-project-membership-host-ids','{"one":"local","two":"local","alpha":"local"}'),
        ('global','project-order','["b","a"]');"#
    ).unwrap();
    let history = Connection::open(dir.path().join("thread_history_1.sqlite")).unwrap();
    history.execute_batch(
        r#"CREATE TABLE thread_items(thread_id TEXT, item_id TEXT, rollout_ordinal INTEGER,
        created_at_ms INTEGER, item_type TEXT, item_json TEXT);
        INSERT INTO thread_items VALUES ('two','item1',1,2200,'agentMessage',
        '{"type":"agentMessage","text":"Local check <img src=x>"}');
        CREATE TABLE thread_turns(thread_id TEXT, status TEXT, rollout_ordinal INTEGER, started_at INTEGER,
        completed_at INTEGER, duration_ms INTEGER);
        INSERT INTO thread_turns VALUES
        ('two','inProgress',1,unixepoch('now'),NULL,NULL),
        ('alpha','inProgress',1,unixepoch('now')-10,NULL,NULL);"#
    ).unwrap();
    let profile = dir.path().to_path_buf();
    let desktop = Desktop::isolated(dir.path().join("settings"), move |_| {
        Ok(Some(profile.clone()))
    });
    (dir, desktop)
}

fn check(window: WebviewWindow) {
    let mut last = "starting".to_owned();
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(150));
        let (tx, rx) = mpsc::channel();
        if window
            .eval_with_callback(include_str!("../../tests/native.js"), move |result| {
                let _ = tx.send(result);
            })
            .is_err()
        {
            eprintln!("WebView evaluation unavailable");
            break;
        }
        // Wry queues scripts submitted during navigation without a callback.
        let Ok(value) = rx.recv_timeout(Duration::from_millis(650)) else {
            continue;
        };
        let value = serde_json::from_str::<[String; 1]>(&value)
            .map(|[v]| v)
            .unwrap_or_else(|_| "no value".to_owned());
        if value != last {
            println!("WebView step {value}");
            last = value;
        }
        if last == "passed" {
            window.app_handle().exit(0);
            return;
        }
    }
    window.app_handle().exit(1);
}

fn main() {
    let (dir, desktop) = profiles();
    let mut context = tauri::generate_context!();
    // Hidden WebKitGTK windows have a zero-width viewport. Map the test
    // window on Linux (under Xvfb in CI) so the sidebar can actually resize.
    let window = &mut context.config_mut().app.windows[0];
    window.visible = cfg!(target_os = "linux");
    window.focus = false;
    window.incognito = true;
    let app = agent_trace::app()
        .append_invoke_initialization_script(
            r#";window.addEventListener('error', event => {
              window.checkError = event.message || event.target?.tagName || 'resource error'
            }, true)
            window.addEventListener('unhandledrejection', event => {
              window.checkError = event.reason?.message || 'promise rejected'
            });"#,
        )
        .setup(move |app| {
            // Replace the default setup. Only the system chooser is substituted.
            app.manage(desktop);
            let window = app.get_webview_window("main").unwrap();
            thread::spawn(move || check(window));
            Ok(())
        })
        .build(context)
        .unwrap();
    let status = app.run_return(|_, _| {});
    drop(dir);
    std::process::exit(status);
}
