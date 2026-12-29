//! Exercise the same public boundary as the desktop shell, without local profiles.
use agent_trace_core::monitor::{validate_profile, Monitor, ProfileConfig, Session, Snapshot};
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
const DESKTOP: &str = ".codex-global-state.sqlite";
const TASK: &str = "Synthetic private task: verify an offline import in the example project.";

fn config(id: &str, root: &Path) -> ProfileConfig {
    ProfileConfig {
        id: id.into(),
        name: "Example".into(),
        directory: root.canonicalize().unwrap_or_else(|_| root.to_owned()),
        icon: "terminal".into(),
        color: "blue".into(),
        enabled: true,
    }
}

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

fn project(snapshot: &Snapshot, key: &str) -> Value {
    serde_json::to_value(find(snapshot, key)).unwrap()["project"].take()
}

fn desktop_projects(root: &Path) -> Connection {
    let db = Connection::open(root.join(DESKTOP)).unwrap();
    db.execute_batch(
        r#"CREATE TABLE settings (scope TEXT, key TEXT, value TEXT, PRIMARY KEY(scope, key));
           INSERT INTO settings VALUES
             ('global','local-projects','{
               "a":{"id":"a","name":"Atlas","rootPaths":["/private-root"]},
               "b":{"id":"b","name":"Borealis"},
               "c":{"id":"other","name":"Mismatched ID"}}'),
             ('global','project-order','["b","a"]'),
             ('global','thread-project-assignments','{
               "one":{"projectKind":"local","projectId":"a"},
               "two":{"projectKind":"local","projectId":"b"},
               "removed":{"projectKind":"local","projectId":"a"},
               "remote":{"projectKind":"local","projectId":"a"},
               "cloud":{"projectKind":"cloud","projectId":"a"},
               "deleted":{"projectKind":"local","projectId":"missing"},
               "mismatch":{"projectKind":"local","projectId":"c"}}'),
             ('global','thread-project-membership-host-ids','{
               "one":"local","two":"local","removed":"local","remote":"other",
               "cloud":"local","deleted":"local","mismatch":"local"}'),
             ('global','projectless-thread-ids','["removed"]'),
             ('other','local-projects','{"a":{"id":"a","name":"Private account"}}'),
             ('global','unrelated','private settings');"#,
    )
    .unwrap();
    db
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
fn desktop_projects_follow_explicit_memberships_even_in_a_shared_folder() {
    let first = profile();
    let second = profile();
    let root = first.path();
    let unresolved = [
        "removed",
        "remote",
        "cloud",
        "deleted",
        "mismatch",
        "ambiguous",
    ];
    for id in ["one", "two", "direct"].into_iter().chain(unresolved) {
        session(root, id, "vscode");
    }
    session(second.path(), "one", "vscode");
    Connection::open(root.join(STATE))
        .unwrap()
        .execute_batch(
            "ALTER TABLE threads ADD COLUMN project_id TEXT;
             CREATE TABLE projects (id TEXT, name TEXT, position INTEGER);
             INSERT INTO projects VALUES ('p','Catalog',4),('q','A',1),('q','B',2);
             UPDATE threads SET project_id='p' WHERE id!='two';
             UPDATE threads SET project_id='q' WHERE id='ambiguous';",
        )
        .unwrap();
    drop(desktop_projects(root));

    let before = contents(root);
    let mut monitor = Monitor::new(vec![config("first", root), config("second", second.path())]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.runs.len(), 4 + unresolved.len());
    assert_eq!(
        project(snapshot, "first:one"),
        json!({"id":"a","name":"Atlas","position":1})
    );
    assert_eq!(
        project(snapshot, "first:two"),
        json!({"id":"b","name":"Borealis","position":0})
    );
    assert_eq!(
        project(snapshot, "first:direct"),
        json!({"id":"p","name":"Catalog","position":4})
    );
    for id in unresolved {
        assert!(project(snapshot, &format!("first:{id}")).is_null(), "{id}");
    }
    assert!(project(snapshot, "second:one").is_null());
    let serialized = serde_json::to_string(snapshot).unwrap();
    assert!(!serialized.contains("/private-root"));
    assert!(!serialized.contains("private settings"));
    assert!(before == contents(root));

    // A malformed sibling must not erase a valid, explicit exclusion from Desktop.
    Connection::open(root.join(DESKTOP))
        .unwrap()
        .execute_batch(
            r#"UPDATE settings SET value='["direct",null]' WHERE key='projectless-thread-ids';"#,
        )
        .unwrap();
    let updated = monitor.refresh(true);
    assert!(project(updated, "first:direct").is_null());
    assert_eq!(project(updated, "first:one")["name"], "Atlas");
}

#[test]
fn desktop_projects_only_accept_local_assignments_and_allow_an_older_hostless_schema() {
    let dir = profile();
    let root = dir.path();
    session(root, "one", "vscode");
    let db = desktop_projects(root);
    let mut monitor = Monitor::new(vec![config("first", root)]);

    // Missing this thread in a host map is different from a version without a map.
    db.execute_batch(
        "UPDATE settings SET value='{}' WHERE key='thread-project-membership-host-ids';",
    )
    .unwrap();
    assert!(project(monitor.refresh(false), "first:one").is_null());
    db.execute_batch("DELETE FROM settings WHERE key='thread-project-membership-host-ids';")
        .unwrap();
    assert_eq!(project(monitor.refresh(true), "first:one")["id"], "a");

    db.execute_batch("UPDATE settings SET value='[' WHERE key='projectless-thread-ids';")
        .unwrap();
    assert!(project(monitor.refresh(true), "first:one").is_null());

    db.execute_batch(
        "DELETE FROM settings WHERE key='projectless-thread-ids';
         UPDATE settings SET value='{}' WHERE key='local-projects' AND scope='global';",
    )
    .unwrap();
    assert!(project(monitor.refresh(true), "first:one").is_null());
}

#[test]
fn missing_or_incompatible_desktop_settings_keep_the_direct_catalog_and_history() {
    let dir = profile();
    let root = dir.path();
    session(root, "one", "vscode");
    Connection::open(root.join(STATE))
        .unwrap()
        .execute_batch(
            "ALTER TABLE threads ADD COLUMN project_id TEXT;
             CREATE TABLE projects (id TEXT, name TEXT);
             INSERT INTO projects VALUES ('p','Catalog');
             UPDATE threads SET project_id='p';",
        )
        .unwrap();
    let mut monitor = Monitor::new(vec![config("first", root)]);
    let expected = json!({"id":"p","name":"Catalog","position":null});
    assert_eq!(project(monitor.refresh(false), "first:one"), expected);
    assert!(!root.join(DESKTOP).exists());

    fs::write(root.join(DESKTOP), b"invalid optional database").unwrap();
    let before = contents(root);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.sources[0].state, "ready");
    assert_eq!(project(snapshot, "first:one"), expected);
    assert!(monitor.detail("first:one", None).unwrap().available);
    assert!(before == contents(root));
}

#[test]
fn desktop_project_changes_in_the_wal_refresh_the_same_session() {
    let dir = profile();
    let root = dir.path();
    session(root, "one", "vscode");
    let mut monitor = Monitor::new(vec![config("first", root)]);
    let initial = monitor.refresh(false);
    assert!(project(initial, "first:one").is_null());
    let revision = initial.revision;

    let db = desktop_projects(root);
    db.pragma_update(None, "journal_mode", "WAL").unwrap();
    db.execute(
        "UPDATE settings SET value='[]' WHERE key='project-order'",
        [],
    )
    .unwrap();
    let state = fs::read(root.join(STATE)).unwrap();
    let desktop = fs::read(root.join(DESKTOP)).unwrap();
    let first = monitor.refresh(false);
    assert_ne!(first.revision, revision);
    assert_eq!(
        project(first, "first:one"),
        json!({"id":"a","name":"Atlas","position":null})
    );

    db.execute(
        r#"UPDATE settings SET value='{"one":{"projectKind":"local","projectId":"b"}}'
           WHERE key='thread-project-assignments'"#,
        [],
    )
    .unwrap();
    let snapshot = monitor.refresh(false);
    assert_eq!(project(snapshot, "first:one")["name"], "Borealis");
    assert!(fs::read(root.join(STATE)).unwrap() == state);
    assert!(fs::read(root.join(DESKTOP)).unwrap() == desktop);

    db.execute(
        "UPDATE settings SET value='{' WHERE key='thread-project-assignments'",
        [],
    )
    .unwrap();
    let failed = monitor.refresh(false);
    assert!(project(failed, "first:one").is_null());
    assert_eq!(failed.sources[0].state, "ready");
}

#[cfg(unix)]
#[test]
fn symlinked_desktop_settings_cannot_assign_a_project_from_another_profile() {
    let selected = profile();
    let other = profile();
    session(selected.path(), "one", "vscode");
    drop(desktop_projects(other.path()));
    std::os::unix::fs::symlink(other.path().join(DESKTOP), selected.path().join(DESKTOP)).unwrap();
    let mut monitor = Monitor::new(vec![config("first", selected.path())]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.sources[0].state, "ready");
    assert!(project(snapshot, "first:one").is_null());
}

#[test]
fn empty_and_disabled_sources_ignore_receipts_and_unrelated_changes() {
    let dir = profile();
    let mut disabled = config("ignored", dir.path());
    disabled.enabled = false;
    for profiles in [vec![], vec![disabled]] {
        let count = profiles.len();
        let links = tempdir().unwrap();
        let pending = links.path().join("receipts");
        let mut monitor = Monitor::new(profiles).with_receipts(Some(pending.clone()));
        let first = monitor.refresh(false);
        assert_eq!(first.sources.len(), count);
        assert!(first.sources.iter().all(|s| s.state == "disabled"));
        assert!(first.runs.is_empty());
        let revision = first.revision;

        fs::create_dir(pending).unwrap();
        session(dir.path(), &format!("changed-{count}"), "cli");
        assert_eq!(monitor.refresh(false).revision, revision);
        assert_eq!(monitor.refresh(true).revision, revision);
    }
}

#[test]
fn validation_accepts_partial_profiles_but_reports_missing_and_incompatible_sources() {
    let empty = tempdir().unwrap();
    let root = empty.path().canonicalize().unwrap();
    assert_eq!(validate_profile(&root), Err("missing"));
    assert!(!root.join(STATE).exists());
    assert_eq!(validate_profile(&root.join("missing")), Err("missing"));
    assert_eq!(validate_profile(Path::new("relative")), Err("unavailable"));

    Connection::open(root.join(STATE))
        .unwrap()
        .execute_batch("CREATE TABLE threads(title TEXT)")
        .unwrap();
    assert_eq!(validate_profile(&root), Err("unavailable"));
    // SQLite resolves ID and id alike, but the catalog projects exact field names.
    Connection::open(root.join(STATE))
        .unwrap()
        .execute_batch("ALTER TABLE threads ADD COLUMN ID TEXT")
        .unwrap();
    assert_eq!(validate_profile(&root), Err("unavailable"));

    let dir = profile();
    let root = dir.path().canonicalize().unwrap();
    let original = contents(&root);
    assert_eq!(validate_profile(&root), Ok(()));
    assert!(original == contents(&root));
    fs::rename(root.join(HISTORY), root.join("history.bak")).unwrap();
    let partial = contents(&root);
    assert_eq!(validate_profile(&root), Ok(()));
    assert!(partial == contents(&root));
}

#[test]
fn duplicate_config_entries_cannot_mix_directories_or_keys() {
    let first = profile();
    let second = profile();
    session(first.path(), "shared", "vscode");
    session(second.path(), "shared", "vscode");
    let mut monitor = Monitor::new(vec![
        config("first", first.path()),
        config("first", second.path()),
        config("second", first.path()),
        config("malformed:id", second.path()),
        config("second", second.path()),
    ]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.sources.len(), 2);
    assert_eq!(snapshot.runs.len(), 2);
    assert_eq!(snapshot.sources[0].id, "first");
    assert_eq!(snapshot.sources[1].id, "second");
}

#[cfg(unix)]
#[test]
fn a_symlink_cannot_replace_a_saved_profile_between_refresh_and_selection() {
    use std::os::unix::fs::symlink;

    let parent = tempdir().unwrap();
    let root = parent.path().canonicalize().unwrap().join("chosen");
    let selected = profile();
    let other = profile();
    session(selected.path(), "shared", "vscode");
    let log = session(other.path(), "shared", "vscode");
    append(
        &log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":777},"model_context_window":4096
        }}}),
    );
    let original = contents(other.path());
    fs::rename(selected.path(), &root).unwrap();
    let saved = config("first", &root);
    let mut monitor = Monitor::new(vec![saved.clone()]);
    assert_eq!(monitor.refresh(false).sources[0].state, "ready");
    assert!(monitor
        .detail("first:shared", None)
        .unwrap()
        .context
        .is_none());

    fs::rename(&root, selected.path()).unwrap();
    symlink(other.path(), &root).unwrap();
    assert_eq!(validate_profile(&root), Err("unavailable"));
    assert!(monitor.detail("first:shared", None).is_none());
    assert!(monitor.metrics(&["first:shared".into()]).is_empty());
    for mut instance in [monitor, Monitor::new(vec![saved])] {
        let snapshot = instance.refresh(false);
        assert_eq!(snapshot.sources[0].state, "unavailable");
        assert!(snapshot.runs.is_empty());
    }
    assert!(original == contents(other.path()));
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
    let mut monitor = Monitor::new(vec![config("first", root)]);
    let snapshot = monitor.refresh(false);
    let revision = snapshot.revision;
    assert_eq!(snapshot.sources[0].state, "ready");
    assert_eq!(snapshot.runs.len(), 2);
    assert_eq!(find(snapshot, "first:main").thread.tokens, Some(9200));
    assert_eq!(monitor.refresh(false).revision, revision);
    let detail = monitor.detail("first:main", None).unwrap();
    assert!(detail.available);
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].text, html);
    let context = detail.context.unwrap();
    assert_eq!((context.used, context.limit), (930, 4096));
    let worker = monitor.detail("first:worker", None).unwrap();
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
    assert!(monitor.refresh(false).revision > revision);
    for mut instance in [monitor, Monitor::new(vec![config("first", root)])] {
        let snapshot = instance.refresh(false);
        assert_eq!(snapshot.runs.len(), 2);
        let worker = find(snapshot, "first:worker");
        assert_eq!(worker.parent.as_deref(), Some("first:main"));
        assert_eq!(worker.evidence, Some("native"));
        let detail = instance.detail("first:main", None).unwrap();
        assert_eq!(
            detail
                .events
                .iter()
                .map(|event| event.ordinal)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(detail.events[1].text, "Done");
        let page = instance.detail("first:main", Some(2)).unwrap();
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
    let child_log = session(cli.path(), "shared", "exec");
    append(
        &child_log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":701},"model_context_window":4096
        }}}),
    );
    event(
        &Connection::open(desktop.path().join(HISTORY)).unwrap(),
        "shared",
        1,
        launch(Some("shared")),
    );
    let original = [contents(desktop.path()), contents(cli.path())];
    let mut monitor = Monitor::new(vec![
        config("first", desktop.path()),
        config("second", cli.path()),
    ]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.runs.len(), 2);
    assert_eq!(find(snapshot, "first:shared").parent, None);
    let child = find(snapshot, "second:shared");
    assert_eq!(child.parent.as_deref(), Some("first:shared"));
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
    let metrics = monitor.metrics(&["first:shared".into(), "second:shared".into()]);
    assert!(metrics["first:shared"].context.is_none());
    assert_eq!(metrics["second:shared"].context.as_ref().unwrap().used, 701);
    assert!(monitor
        .detail("second:shared", None)
        .unwrap()
        .events
        .is_empty());
    assert_eq!(
        monitor.detail("first:shared", None).unwrap().events.len(),
        1
    );
    assert!(monitor.detail("shared", None).is_none());

    let mut first = config("first", desktop.path());
    let mut second = config("second", cli.path());
    first.enabled = false;
    let mut monitor = Monitor::new(vec![first.clone(), second.clone()]);
    let disabled = monitor.refresh(false);
    assert_eq!(disabled.sources[0].state, "disabled");
    assert_eq!(disabled.runs.len(), 1);
    assert_eq!(disabled.runs[0].parent, None);
    assert_eq!(disabled.runs[0].evidence, None);
    assert!(monitor.detail("first:shared", None).is_none());
    assert!(monitor.metrics(&["first:shared".into()]).is_empty());

    first.enabled = true;
    second.name = "Работа: CLI".into();
    second.icon = "briefcase".into();
    second.color = "purple".into();
    let mut monitor = Monitor::new(vec![second.clone(), first]);
    let restored = monitor.refresh(false);
    let source = &restored.sources[0];
    assert_eq!(source.id, second.id);
    assert_eq!(source.name, second.name);
    assert_eq!(source.icon, second.icon);
    assert_eq!(source.color, second.color);
    let child = find(restored, "second:shared");
    assert_eq!(child.profile_id, second.id);
    assert_eq!(child.profile, second.name);
    assert_eq!(child.parent.as_deref(), Some("first:shared"));
    assert_eq!(child.evidence, Some("id"));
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

    let mut monitor = Monitor::new(vec![
        config("first", desktop.path()),
        config("second", cli.path()),
    ]);
    let first = monitor.refresh(false);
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
    let updated = monitor.refresh(false);
    assert!(updated.revision > revision);
    assert_eq!(find(updated, "second:a").parent, None);
    let b = find(updated, "second:b");
    assert_eq!(b.parent.as_deref(), Some("first:parent"));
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

    let mut monitor = Monitor::new(vec![config("first", root)]);
    let first = monitor.refresh(false);
    assert_eq!(first.sources[0].state, "ready");
    assert!(first.runs.iter().all(|run| run.turn.is_none()));
    assert_eq!(first.runs[0].key, "first:first");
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
    let second = monitor.refresh(false);
    assert_eq!(second.runs[0].key, "first:second");
    assert_eq!(second.runs[0].thread.updated, 140000);
    assert_eq!(second.runs[1].thread.updated, 135000);
    assert!(before == fs::read(&wal).unwrap());

    // Test a cold restart without SQLite's shared-memory bookkeeping files.
    writer
        .execute_batch("PRAGMA journal_mode = DELETE;")
        .unwrap();
    drop(writer);
    let original = contents(root);
    let mut restarted = Monitor::new(vec![config("first", root)]);
    let final_snapshot = restarted.refresh(false);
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

    let mut monitor = Monitor::new(vec![config("first", root), config("second", &missing)]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.sources[0].state, "partial");
    assert_eq!(snapshot.sources[1].state, "missing");
    let orphan = find(snapshot, "first:orphan");
    assert_eq!(orphan.parent, None);
    assert_eq!(orphan.evidence, None);
    let detail = monitor.detail("first:orphan", None).unwrap();
    assert!(!detail.available);
    assert!(detail.events.is_empty());
    assert!(!missing.exists());
    assert!(initial == contents(root));

    fs::rename(backup, history).unwrap();
    assert_eq!(monitor.refresh(false).sources[0].state, "ready");
    assert!(monitor.detail("first:orphan", None).unwrap().available);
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

    let mut monitor = Monitor::new(vec![config("first", root)]);
    let snapshot = monitor.refresh(false);
    let latest = find(snapshot, "first:main").turn.as_ref().unwrap();
    assert_eq!(latest.status, "inProgress");
    assert_eq!(latest.started, 130000);
    let detail = monitor.detail("first:main", None).unwrap();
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
    let batch = monitor.metrics(&["first:main".into(), "nonexistent".into()]);
    assert_eq!(batch.len(), 1);
    let node = &batch["first:main"];
    assert_eq!(node.settings.len(), 3);
    assert_eq!(node.settings[1].effort, None);
    assert_eq!(node.settings[2].model, last.model);
    assert!(node.settings.iter().all(|s| s.cwd.is_none()));
    let projection = serde_json::to_value(node).unwrap();
    assert!(projection.get("events").is_none());
    assert!(projection.get("handoffs").is_none());
    assert!(monitor
        .detail("first:main", Some(10))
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

    let mut monitor = Monitor::new(vec![config("first", root)]);
    let snapshot = monitor.refresh(false);
    assert_eq!(snapshot.sources[0].state, "partial");
    let detail = monitor.detail("first:shared", None).unwrap();
    assert!(!detail.available);
    assert!(detail.context.is_none());
    assert!(detail.events.is_empty());
    assert!(original == contents(other.path()));
}

#[test]
fn active_log_updates_trigger_a_new_snapshot_without_sqlite_writes() {
    let dir = profile();
    let log = session(dir.path(), "selected", "vscode");
    let mut monitor = Monitor::new(vec![config("first", dir.path())]);
    let first = monitor.refresh(false).revision;
    assert!(monitor
        .detail("first:selected", None)
        .unwrap()
        .context
        .is_none());
    assert_eq!(monitor.refresh(false).revision, first);
    append(
        &log,
        json!({"type":"event_msg","payload":{"type":"token_count","info":{
            "last_token_usage":{"total_tokens":777},"model_context_window":4096
        }}}),
    );
    assert_ne!(monitor.refresh(false).revision, first);
    let detail = monitor.detail("first:selected", None).unwrap();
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
    let mut monitor = Monitor::new(vec![config("first", dir.path())]);
    monitor.refresh(false);
    assert!(monitor
        .detail("first:selected", None)
        .unwrap()
        .context
        .is_none());
    assert_eq!(
        monitor
            .detail("first:other", None)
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
    let mut monitor = Monitor::new(vec![config("first", a.path()), config("second", b.path())])
        .with_receipts(Some(receipts.path().to_owned()));
    let snapshot = monitor.refresh(false);
    let linked = snapshot.runs.iter().find(|r| r.thread.id == child).unwrap();
    assert_eq!(linked.parent, Some(format!("first:{first}")));
    assert_eq!(linked.evidence, Some("recorded"));
    write("44444444-4444-4444-4444-444444444444");
    assert!(monitor
        .refresh(true)
        .runs
        .iter()
        .all(|r| r.parent.is_none()));
    write(second);
    let changed = monitor.refresh(true);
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
    let mut monitor = Monitor::new(vec![
        config("first", desktop.path()),
        config("second", cli.path()),
    ])
    .with_receipts(Some(receipts.path().to_owned()));
    let key = format!("second:{child}");

    // A prompt match to another parent does not conflict with the receipt.
    for (parent, header) in [(second, None), (first, Some(child))] {
        event(&history, parent, 1, launch(header));
        let linked = find(monitor.refresh(true), &key);
        assert_eq!(linked.parent, Some(format!("first:{first}")));
        assert_eq!(linked.evidence, Some("recorded"));
    }

    event(&history, second, 2, launch(Some(child)));
    let before = [contents(desktop.path()), contents(cli.path())];
    for force in [false, true] {
        let unlinked = find(monitor.refresh(force), &key);
        assert_eq!(unlinked.parent, None);
        assert_eq!(unlinked.evidence, None);
    }
    assert!(before == [contents(desktop.path()), contents(cli.path())]);

    // Two entries from the same parent agree with the receipt.
    history
        .execute("DELETE FROM thread_items WHERE thread_id = ?1", [second])
        .unwrap();
    event(&history, first, 2, launch(Some(child)));
    let linked = find(monitor.refresh(true), &key);
    assert_eq!(linked.parent, Some(format!("first:{first}")));
    assert_eq!(linked.evidence, Some("recorded"));
}

#[test]
fn disabling_a_directory_survives_reordering_the_profile_list() {
    let desktop = profile();
    let cli = profile();
    session(cli.path(), "hidden", "exec");
    session(desktop.path(), "visible", "vscode");
    let mut disabled = config("second", cli.path());
    disabled.enabled = false;
    let visible = config("first", desktop.path());
    for roots in [
        vec![visible.clone(), disabled.clone()],
        vec![disabled.clone(), visible],
        vec![disabled],
    ] {
        let mut monitor = Monitor::new(roots);
        let snapshot = monitor.refresh(false);
        assert!(snapshot.runs.iter().all(|r| r.thread.id != "hidden"));
        assert!(snapshot.sources.iter().any(|s| s.state == "disabled"));
        assert!(monitor.detail("second:hidden", None).is_none());
        assert!(monitor.metrics(&["second:hidden".into()]).is_empty());
    }
}
