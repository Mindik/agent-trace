//! Exercise the same public boundary as the desktop shell, without local profiles.
use agent_trace_core::monitor::{Monitor, Session, Snapshot};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{tempdir, TempDir};

const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";
const TASK: &str = "Synthetic private task: verify an offline import in the example project.";

fn profile() -> TempDir {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("sessions")).unwrap();
    Connection::open(dir.path().join(STATE))
        .unwrap()
        .execute_batch(
            "CREATE TABLE threads (
            id TEXT PRIMARY KEY, source TEXT, first_user_message TEXT, rollout_path TEXT,
            agent_path TEXT, cwd TEXT DEFAULT '/example', created_at_ms INTEGER DEFAULT 121000,
            updated_at_ms INTEGER DEFAULT 122000, tokens_used INTEGER DEFAULT 9200
         );
         CREATE TABLE thread_spawn_edges (parent_thread_id TEXT, child_thread_id TEXT);",
        )
        .unwrap();
    Connection::open(dir.path().join(HISTORY))
        .unwrap()
        .execute_batch(
            "CREATE TABLE thread_items (
            thread_id TEXT, turn_id TEXT, item_id TEXT, rollout_ordinal INTEGER,
            created_at_ms INTEGER, item_type TEXT, item_json TEXT,
            UNIQUE (thread_id, rollout_ordinal)
         );
         CREATE TABLE thread_turns (
            thread_id TEXT, turn_id TEXT, rollout_ordinal INTEGER, rollout_byte_offset INTEGER,
            rollout_end_byte_offset INTEGER, status TEXT, started_at INTEGER,
            completed_at INTEGER, duration_ms INTEGER,
            UNIQUE (thread_id, rollout_ordinal)
         );",
        )
        .unwrap();
    dir
}

fn session(root: &Path, id: &str, source: &str) -> PathBuf {
    let relative = format!("sessions/rollout-{id}.jsonl");
    Connection::open(root.join(STATE)).unwrap().execute(
        "INSERT INTO threads (id, source, first_user_message, rollout_path) VALUES (?1, ?2, ?3, ?4)",
        params![id, source, TASK, relative],
    ).unwrap();

    let log = root.join(relative);
    append(&log, json!({"type":"session_meta","payload":{"id":id}}));
    log
}

fn append(log: &Path, record: Value) -> u64 {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap();
    let offset = file.metadata().unwrap().len();
    writeln!(file, "{record}").unwrap();
    offset
}

fn event(db: &Connection, thread: &str, ordinal: i64, data: Value) {
    db.execute(
        "INSERT INTO thread_items VALUES (?1, 'turn', ?2, ?3, 120000, ?4, ?5)",
        params![
            thread,
            format!("item-{ordinal}"),
            ordinal,
            data["type"].as_str().unwrap(),
            data.to_string()
        ],
    )
    .unwrap();
}

fn launch(id: Option<&str>) -> Value {
    let output = id.map(|id| {
        format!("OpenAI Codex v1.0\n-----\nworkdir: /example\nsession id: {id}\n-----\n")
    });
    json!({
        "type":"commandExecution", "cwd":"/example",
        "command":format!("codex2 exec --sandbox read-only '{TASK}'"),
        "status":if id.is_some() { "completed" } else { "inProgress" },
        "aggregatedOutput":output
    })
}

fn find<'a>(snapshot: &'a Snapshot, key: &str) -> &'a Session {
    snapshot.runs.iter().find(|run| run.key == key).unwrap()
}

// Include unexpected sidecars in the comparison. The normal fixtures have
// closed their writers before each read, so no WAL bookkeeping is expected.
fn contents(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for dir in [root.to_owned(), root.join("sessions")] {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                files.insert(path.clone(), fs::read(path).unwrap());
            }
        }
    }
    files
}

#[test]
fn refresh_and_restart_preserve_a_native_link_without_duplicating_events_or_writing_sources() {
    let dir = profile();
    let root = dir.path();
    let log = session(root, "main", "vscode");
    session(root, "worker", "subagent");
    Connection::open(root.join(STATE))
        .unwrap()
        .execute_batch(
            "INSERT INTO thread_spawn_edges VALUES ('main', 'worker');
         UPDATE threads SET agent_path = '/root/worker' WHERE id = 'worker';",
        )
        .unwrap();
    append(
        &log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":930},"model_context_window":4096
        }}}),
    );
    append(
        &log,
        json!({"type":"response_item","timestamp":"2026-01-01T10:00:00Z","payload":{
            "type":"function_call","namespace":"collaboration","name":"spawn_agent",
            "arguments":json!({"task_name":"worker","message":"Review the importer"}).to_string()
        }}),
    );

    let html = "<script>synthetic()</script>";
    event(
        &Connection::open(root.join(HISTORY)).unwrap(),
        "main",
        1,
        json!({"type":"userMessage","content":[{"type":"text","text":html}]}),
    );
    let before = contents(root);
    let mut monitor = Monitor::new(vec![root.to_owned()]);
    let snapshot = monitor.refresh(&[], false);
    let revision = snapshot.revision;
    assert_eq!(snapshot.sources[0].state, "ready");
    assert_eq!(snapshot.runs.len(), 2);
    assert_eq!(find(snapshot, "Desktop:main").thread.tokens, Some(9200));
    assert_eq!(monitor.refresh(&[], false).revision, revision);
    let detail = monitor.detail("Desktop:main", None).unwrap();
    assert!(detail.available);
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].text, html);
    let context = detail.context.unwrap();
    assert_eq!((context.used, context.limit), (930, 4096));
    let worker = monitor.detail("Desktop:worker", None).unwrap();
    assert!(worker.context.is_none());
    assert_eq!(worker.handoffs.len(), 1);
    assert_eq!(worker.handoffs[0].text, "Review the importer");
    assert!(before == contents(root));

    // Grow the file so refresh also works on filesystems with coarse timestamps.
    event(
        &Connection::open(root.join(HISTORY)).unwrap(),
        "main",
        2,
        json!({"type":"agentMessage","phase":"final_answer","text":"Done","padding":"x".repeat(8192)}),
    );
    let updated = contents(root);
    assert!(monitor.refresh(&[], false).revision > revision);
    for mut instance in [monitor, Monitor::new(vec![root.to_owned()])] {
        let snapshot = instance.refresh(&[], false);
        assert_eq!(snapshot.runs.len(), 2);
        let worker = find(snapshot, "Desktop:worker");
        assert_eq!(worker.parent.as_deref(), Some("Desktop:main"));
        assert_eq!(worker.evidence, Some("native"));
        let detail = instance.detail("Desktop:main", None).unwrap();
        assert_eq!(
            detail
                .events
                .iter()
                .map(|event| event.ordinal)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(detail.events[1].text, "Done");
        let page = instance.detail("Desktop:main", Some(2)).unwrap();
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].text, html);
        assert!(page.context.is_none());
        assert!(page.handoffs.is_empty());
        assert!(updated == contents(root));
    }
}

#[test]
fn identical_ids_are_scoped_by_profile_and_disabled_sources_leave_no_links_or_details() {
    let desktop = profile();
    let cli = profile();
    session(desktop.path(), "shared", "vscode");
    session(cli.path(), "shared", "exec");
    event(
        &Connection::open(desktop.path().join(HISTORY)).unwrap(),
        "shared",
        1,
        launch(Some("shared")),
    );
    let original = [contents(desktop.path()), contents(cli.path())];
    let mut monitor = Monitor::new(vec![desktop.path().to_owned(), cli.path().to_owned()]);
    let snapshot = monitor.refresh(&[], false);
    assert_eq!(snapshot.runs.len(), 2);
    assert_eq!(find(snapshot, "Desktop:shared").parent, None);
    let child = find(snapshot, "codex2:shared");
    assert_eq!(child.parent.as_deref(), Some("Desktop:shared"));
    assert_eq!(child.evidence, Some("id"));

    let json = serde_json::to_value(snapshot).unwrap();
    for run in json["runs"].as_array().unwrap() {
        for field in [
            "prompt",
            "rollout",
            "rollout_path",
            "id",
            "first_user_message",
            "item_json",
            "thread",
        ] {
            assert!(run.get(field).is_none(), "leaked field {field}");
        }
    }
    let encoded = json.to_string();
    assert!(!encoded.contains(TASK));
    assert!(!encoded.contains("rollout-shared.jsonl"));
    assert!(!encoded.contains("OpenAI Codex v"));
    assert!(monitor
        .detail("codex2:shared", None)
        .unwrap()
        .events
        .is_empty());
    assert_eq!(
        monitor.detail("Desktop:shared", None).unwrap().events.len(),
        1
    );
    assert!(monitor.detail("shared", None).is_none());

    let disabled = monitor.refresh(
        &[desktop
            .path()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into()],
        false,
    );
    assert_eq!(disabled.sources[0].state, "disabled");
    assert_eq!(disabled.runs.len(), 1);
    assert_eq!(disabled.runs[0].parent, None);
    assert_eq!(disabled.runs[0].evidence, None);
    assert!(monitor.detail("Desktop:shared", None).is_none());

    let restored = monitor.refresh(&[], false);
    assert_eq!(find(restored, "codex2:shared").evidence, Some("id"));
    assert!(original == [contents(desktop.path()), contents(cli.path())]);
}

#[test]
fn ambiguous_launch_stays_unlinked_until_its_existing_wal_row_receives_a_session_id() {
    let desktop = profile();
    let cli = profile();
    session(desktop.path(), "parent", "vscode");
    session(cli.path(), "a", "exec");
    session(cli.path(), "b", "exec");
    let writer = Connection::open(desktop.path().join(HISTORY)).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    event(&writer, "parent", 1, launch(None));
    let rowid = writer.last_insert_rowid();

    let mut monitor = Monitor::new(vec![desktop.path().to_owned(), cli.path().to_owned()]);
    let first = monitor.refresh(&[], false);
    assert_eq!(first.runs.len(), 3);
    assert!(first
        .runs
        .iter()
        .all(|run| run.parent.is_none() && run.evidence.is_none()));
    let revision = first.revision;

    let changes = writer
        .execute(
            "UPDATE thread_items SET item_json = ?1 WHERE rowid = ?2",
            params![launch(Some("b")).to_string(), rowid],
        )
        .unwrap();
    assert_eq!(changes, 1);
    let wal = desktop.path().join(format!("{HISTORY}-wal"));
    let before = fs::read(&wal).unwrap();
    let updated = monitor.refresh(&[], false);
    assert!(updated.revision > revision);
    assert_eq!(find(updated, "codex2:a").parent, None);
    let b = find(updated, "codex2:b");
    assert_eq!(b.parent.as_deref(), Some("Desktop:parent"));
    assert_eq!(b.evidence, Some("id"));
    assert!(before == fs::read(&wal).unwrap());
}

#[test]
fn latest_public_item_orders_inactive_sessions_even_without_turns() {
    let dir = profile();
    let root = dir.path();
    session(root, "first", "vscode");
    session(root, "second", "vscode");
    Connection::open(root.join(STATE))
        .unwrap()
        .execute(
            "UPDATE threads SET updated_at_ms=125000 WHERE id='second'",
            [],
        )
        .unwrap();
    let writer = Connection::open(root.join(HISTORY)).unwrap();
    writer
        .execute_batch(
            r#"PRAGMA journal_mode = WAL;
               PRAGMA wal_autocheckpoint = 0;
               INSERT INTO thread_items VALUES
                ('first','t','msg',1,130000,'agentMessage','{"text":"Answer"}'),
                ('first','t','late',2,123000,'userMessage','{"content":[{"text":"Question"}]}'),
                ('second','t','old',1,121000,'agentMessage','{"text":"Earlier"}'),
                ('second','t','private',2,160000,'reasoning','{}'),
                ('second','t','broken',3,'unknown','userMessage','{}');"#,
        )
        .unwrap();

    let mut monitor = Monitor::new(vec![root.to_owned()]);
    let first = monitor.refresh(&[], false);
    assert_eq!(first.sources[0].state, "ready");
    assert!(first.runs.iter().all(|run| run.turn.is_none()));
    assert_eq!(first.runs[0].key, "Desktop:first");
    assert_eq!(first.runs[0].thread.updated, 130000);
    assert_eq!(first.runs[1].thread.updated, 125000);

    writer
        .execute_batch(
            r#"INSERT INTO thread_items VALUES
                ('second','t','new',4,140000,'userMessage','{"content":[{"text":"Next"}]}'),
                ('first','t','cmd',3,135000,'commandExecution','{"command":"cargo test"}');"#,
        )
        .unwrap();
    let wal = root.join(format!("{HISTORY}-wal"));
    let before = fs::read(&wal).unwrap();
    let second = monitor.refresh(&[], false);
    assert_eq!(second.runs[0].key, "Desktop:second");
    assert_eq!(second.runs[0].thread.updated, 140000);
    assert_eq!(second.runs[1].thread.updated, 135000);
    assert!(before == fs::read(&wal).unwrap());

    // Test a cold restart without SQLite's shared-memory bookkeeping files.
    writer
        .execute_batch("PRAGMA journal_mode = DELETE;")
        .unwrap();
    drop(writer);
    let original = contents(root);
    let mut restarted = Monitor::new(vec![root.to_owned()]);
    let final_snapshot = restarted.refresh(&[], false);
    assert_eq!(final_snapshot.runs[0].thread.updated, 140000);
    assert_eq!(final_snapshot.runs[1].thread.updated, 135000);
    assert!(original == contents(root));
}

#[test]
fn partial_profile_keeps_catalog_without_inventing_a_missing_parent_or_creating_files() {
    let dir = profile();
    let root = dir.path();
    session(root, "orphan", "subagent");
    Connection::open(root.join(STATE))
        .unwrap()
        .execute(
            "INSERT INTO thread_spawn_edges VALUES ('absent', 'orphan')",
            [],
        )
        .unwrap();
    let history = root.join(HISTORY);
    let backup = root.join("history.bak");
    fs::rename(&history, &backup).unwrap();
    let missing = root.join("missing");
    let initial = contents(root);

    let mut monitor = Monitor::new(vec![root.to_owned(), missing.clone()]);
    let snapshot = monitor.refresh(&[], false);
    assert_eq!(snapshot.sources[0].state, "partial");
    assert_eq!(snapshot.sources[1].state, "missing");
    let orphan = find(snapshot, "Desktop:orphan");
    assert_eq!(orphan.parent, None);
    assert_eq!(orphan.evidence, None);
    let detail = monitor.detail("Desktop:orphan", None).unwrap();
    assert!(!detail.available);
    assert!(detail.events.is_empty());
    assert!(!missing.exists());
    assert!(initial == contents(root));

    fs::rename(backup, history).unwrap();
    assert_eq!(monitor.refresh(&[], false).sources[0].state, "ready");
    assert!(monitor.detail("Desktop:orphan", None).unwrap().available);
}

#[test]
fn settings_use_each_turns_byte_range_and_id_even_when_the_last_turn_is_still_running() {
    let dir = profile();
    let root = dir.path();
    let log = session(root, "main", "vscode");
    let start = append(
        &log,
        json!({"type":"turn_context","payload":{
            "turn_id":"first","model":"small","effort":"medium","cwd":"/пример"
        }}),
    );
    let missing = append(
        &log,
        json!({"type":"turn_context","payload":{
            "turn_id":"unrelated","model":"wrong","effort":"low"
        }}),
    );
    let active = append(
        &log,
        json!({"type":"turn_context","payload":{
            "turn_id":"active","model":"large","effort":"high","cwd":"/example"
        }}),
    );
    Connection::open(root.join(HISTORY))
        .unwrap()
        .execute(
            "INSERT INTO thread_turns VALUES
             ('main', 'active', 30, ?3, NULL, 'inProgress', 130, NULL, NULL),
             ('main', 'first', 10, ?1, ?2, 'completed', 110, 115, 5000),
             ('main', 'missing', 20, ?2, ?3, 'completed', 120, 122, 2000)",
            params![start, missing, active],
        )
        .unwrap();
    let initial = contents(root);

    let mut monitor = Monitor::new(vec![root.to_owned()]);
    let snapshot = monitor.refresh(&[], false);
    let latest = find(snapshot, "Desktop:main").turn.as_ref().unwrap();
    assert_eq!(latest.status, "inProgress");
    assert_eq!(latest.started, 130000);
    let detail = monitor.detail("Desktop:main", None).unwrap();
    assert_eq!(detail.settings.len(), 3);
    let first = &detail.settings[0];
    assert_eq!((first.ordinal, first.at), (10, 110000));
    assert_eq!(first.model.as_deref(), Some("small"));
    assert_eq!(first.effort.as_deref(), Some("medium"));
    assert_eq!(first.cwd.as_deref(), Some("/пример"));
    let unknown = &detail.settings[1];
    assert_eq!(unknown.ordinal, 20);
    assert_eq!(unknown.model, None);
    assert_eq!(unknown.effort, None);
    let last = &detail.settings[2];
    assert_eq!((last.ordinal, last.at), (30, 130000));
    assert_eq!(last.model.as_deref(), Some("large"));
    assert_eq!(last.effort.as_deref(), Some("high"));
    assert_eq!(last.cwd.as_deref(), Some("/example"));
    let batch = monitor.metrics(&["Desktop:main".into(), "nonexistent".into()]);
    assert_eq!(batch.len(), 1);
    let node = &batch["Desktop:main"];
    assert_eq!(node.settings.len(), 3);
    assert_eq!(node.settings[1].effort, None);
    assert_eq!(node.settings[2].model, last.model);
    assert!(node.settings.iter().all(|s| s.cwd.is_none()));
    let projection = serde_json::to_value(node).unwrap();
    assert!(projection.get("events").is_none());
    assert!(projection.get("handoffs").is_none());
    assert!(monitor
        .detail("Desktop:main", Some(10))
        .unwrap()
        .settings
        .is_empty());
    assert!(initial == contents(root));
}

#[cfg(unix)]
#[test]
fn symlinked_history_and_log_cannot_expose_another_profile_with_the_same_id() {
    use std::os::unix::fs::symlink;

    let selected = profile();
    let other = profile();
    let root = selected.path();
    let local_log = session(root, "shared", "vscode");
    let other_log = session(other.path(), "shared", "vscode");
    append(
        &other_log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":777},"model_context_window":4096
        }}}),
    );
    event(
        &Connection::open(other.path().join(HISTORY)).unwrap(),
        "shared",
        1,
        json!({"type":"agentMessage","text":"private response from another profile"}),
    );
    let original = contents(other.path());
    fs::rename(root.join(HISTORY), root.join("original.sqlite")).unwrap();
    fs::rename(&local_log, root.join("original.jsonl")).unwrap();
    symlink(other.path().join(HISTORY), root.join(HISTORY)).unwrap();
    symlink(&other_log, &local_log).unwrap();

    let mut monitor = Monitor::new(vec![root.to_owned()]);
    let snapshot = monitor.refresh(&[], false);
    assert_eq!(snapshot.sources[0].state, "partial");
    let detail = monitor.detail("Desktop:shared", None).unwrap();
    assert!(!detail.available);
    assert!(detail.context.is_none());
    assert!(detail.events.is_empty());
    assert!(original == contents(other.path()));
}

#[test]
fn active_log_updates_trigger_a_new_snapshot_without_sqlite_writes() {
    let dir = profile();
    let log = session(dir.path(), "selected", "vscode");
    let mut monitor = Monitor::new(vec![dir.path().to_owned()]);
    let first = monitor.refresh(&[], false).revision;
    assert!(monitor
        .detail("Desktop:selected", None)
        .unwrap()
        .context
        .is_none());
    assert_eq!(monitor.refresh(&[], false).revision, first);
    append(
        &log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":777},"model_context_window":4096
        }}}),
    );
    assert_ne!(monitor.refresh(&[], false).revision, first);
    let detail = monitor.detail("Desktop:selected", None).unwrap();
    assert_eq!(detail.context.unwrap().used, 777);
}

#[test]
fn an_index_pointing_to_another_session_in_the_same_profile_cannot_mix_logs() {
    let dir = profile();
    session(dir.path(), "selected", "vscode");
    let other = session(dir.path(), "other", "vscode");
    append(
        &other,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":999},"model_context_window":4096
        }}}),
    );
    Connection::open(dir.path().join(STATE))
        .unwrap()
        .execute(
            "UPDATE threads SET rollout_path = ?1 WHERE id='selected'",
            [other.to_str().unwrap()],
        )
        .unwrap();
    let mut monitor = Monitor::new(vec![dir.path().to_owned()]);
    monitor.refresh(&[], false);
    assert!(monitor
        .detail("Desktop:selected", None)
        .unwrap()
        .context
        .is_none());
    assert_eq!(
        monitor
            .detail("Desktop:other", None)
            .unwrap()
            .context
            .unwrap()
            .used,
        999
    );
}

#[test]
fn explicit_receipt_joins_profiles_even_when_output_is_redirected() {
    let a = profile();
    let b = profile();
    let receipts = tempdir().unwrap();
    let first = "11111111-1111-1111-1111-111111111111";
    let second = "22222222-2222-2222-2222-222222222222";
    let child = "33333333-3333-3333-3333-333333333333";
    session(a.path(), first, "vscode");
    session(a.path(), second, "vscode");
    session(b.path(), child, "exec");

    let write = |parent: &str| {
        let path = receipts.path().join(format!("{parent}-{child}.json"));
        let row = json!({"parent_id":parent,"child_id":child,"started_ms":120000});
        fs::write(path, row.to_string()).unwrap();
    };
    write(first);
    let mut monitor = Monitor::new(vec![a.path().to_owned(), b.path().to_owned()])
        .with_receipts(Some(receipts.path().to_owned()));
    let snapshot = monitor.refresh(&[], false);
    let linked = snapshot.runs.iter().find(|r| r.thread.id == child).unwrap();
    assert_eq!(linked.parent, Some(format!("Desktop:{first}")));
    assert_eq!(linked.evidence, Some("recorded"));
    write("44444444-4444-4444-4444-444444444444");
    assert!(monitor
        .refresh(&[], true)
        .runs
        .iter()
        .all(|r| r.parent.is_none()));
    write(second);
    let changed = monitor.refresh(&[], true);
    assert!(changed.runs.iter().all(|r| r.parent.is_none()));
}

#[test]
fn contradictory_cli_headers_cannot_be_resolved_by_a_single_receipt() {
    let desktop = profile();
    let cli = profile();
    let receipts = tempdir().unwrap();
    let first = "11111111-1111-1111-1111-111111111111";
    let second = "22222222-2222-2222-2222-222222222222";
    let child = "33333333-3333-3333-3333-333333333333";
    session(desktop.path(), first, "vscode");
    session(desktop.path(), second, "vscode");
    session(cli.path(), child, "exec");
    let row = json!({"parent_id":first,"child_id":child,"started_ms":120000});
    fs::write(
        receipts.path().join(format!("{first}-{child}.json")),
        row.to_string(),
    )
    .unwrap();

    let history = Connection::open(desktop.path().join(HISTORY)).unwrap();
    let mut monitor = Monitor::new(vec![desktop.path().to_owned(), cli.path().to_owned()])
        .with_receipts(Some(receipts.path().to_owned()));
    let key = format!("codex2:{child}");

    // A prompt match to another parent does not conflict with the receipt.
    for (parent, header) in [(second, None), (first, Some(child))] {
        event(&history, parent, 1, launch(header));
        let linked = find(monitor.refresh(&[], true), &key);
        assert_eq!(linked.parent, Some(format!("Desktop:{first}")));
        assert_eq!(linked.evidence, Some("recorded"));
    }

    event(&history, second, 2, launch(Some(child)));
    let before = [contents(desktop.path()), contents(cli.path())];
    for force in [false, true] {
        let unlinked = find(monitor.refresh(&[], force), &key);
        assert_eq!(unlinked.parent, None);
        assert_eq!(unlinked.evidence, None);
    }
    assert!(before == [contents(desktop.path()), contents(cli.path())]);

    // Two entries from the same parent agree with the receipt.
    history
        .execute("DELETE FROM thread_items WHERE thread_id = ?1", [second])
        .unwrap();
    event(&history, first, 2, launch(Some(child)));
    let linked = find(monitor.refresh(&[], true), &key);
    assert_eq!(linked.parent, Some(format!("Desktop:{first}")));
    assert_eq!(linked.evidence, Some("recorded"));
}

#[test]
fn disabling_a_directory_survives_reordering_the_profile_list() {
    let desktop = profile();
    let cli = profile();
    session(cli.path(), "hidden", "exec");
    session(desktop.path(), "visible", "vscode");
    let disabled = vec![cli
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .to_string()];
    for roots in [
        vec![desktop.path().to_owned(), cli.path().to_owned()],
        vec![cli.path().to_owned()],
    ] {
        let mut monitor = Monitor::new(roots);
        let snapshot = monitor.refresh(&disabled, false);
        assert!(snapshot.runs.iter().all(|r| r.thread.id != "hidden"));
        assert!(snapshot.sources.iter().any(|s| s.state == "disabled"));
    }
}
