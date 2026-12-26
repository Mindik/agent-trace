use super::*;
use rusqlite::Connection;
use tempfile::tempdir;

fn fixture(dir: &Path) -> PathBuf {
    fs::create_dir(dir).unwrap();
    let db = Connection::open(dir.join("state_5.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE threads(id TEXT, title TEXT, source TEXT);
         INSERT INTO threads VALUES ('one', 'Session content', 'cli');",
    )
    .unwrap();
    dir.canonicalize().unwrap()
}

fn add(ticket: &str, name: &str) -> Change {
    Change::Add {
        ticket: ticket.into(),
        name: name.into(),
        icon: "terminal".into(),
        color: "purple".into(),
    }
}

#[test]
fn starting_selecting_and_canceling_do_not_save_or_import() {
    let dir = tempdir().unwrap();
    let root = fixture(&dir.path().join(".codex"));
    let mut store = Registry::open(dir.path(), false).unwrap();
    assert!(store.monitor.refresh(false).sources.is_empty());
    assert_eq!(store.select(dir.path().into()).err(), Some("missing"));
    let chosen = store.select(root).unwrap();
    assert!(store.monitor.refresh(true).runs.is_empty());
    assert_eq!(store.update(add("fake", "Source")).err(), Some("invalid"));
    store.discard();
    assert_eq!(
        store.update(add(&chosen.ticket, "Source")).err(),
        Some("invalid")
    );
    assert!(!store.file.exists());
    assert!(serde_json::from_value::<Change>(serde_json::json!({
        "kind":"add", "ticket":chosen.ticket, "directory":dir.path(),
        "name":"Test","icon":"repo","color":"blue"
    }))
    .is_err());
}

#[test]
fn editing_disabling_and_removing_persist_without_mutating_the_source() {
    let dir = tempdir().unwrap();
    let root = fixture(&dir.path().join(".codex"));
    let path = root.join("state_5.sqlite");
    let original = fs::read(&path).unwrap();
    let open = || Registry::open(dir.path(), false).unwrap();
    let mut store = open();

    let ticket = store.select(root.clone()).unwrap().ticket;
    let snapshot = store.update(add(&ticket, " Личный ")).unwrap();
    assert_eq!(snapshot.sources[0].name, "Личный");
    assert_eq!(snapshot.sources[0].color, "purple");
    assert_eq!(snapshot.sources[0].icon, "terminal");
    assert_eq!(snapshot.sources[0].state, "partial");
    let id = snapshot.sources[0].id.clone();
    let key = &snapshot.runs[0].key;
    assert_eq!(store.update(add(&ticket, "Replay")).err(), Some("invalid"));
    assert_eq!(store.select(root.clone()).err(), Some("duplicate"));
    let saved = fs::read_to_string(&store.file).unwrap();
    assert!(!saved.contains("Session content"));
    assert!(!saved.contains("ticket"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            store.file.metadata().unwrap().permissions().mode() & 0o077,
            0
        );
        let link = dir.path().join("alias");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert_eq!(store.select(link).err(), Some("duplicate"));
    }

    let mut store = open();
    let edited = store
        .update(Change::Edit {
            id: id.clone(),
            name: "Work".into(),
            color: "teal".into(),
            icon: "repo".into(),
        })
        .unwrap();
    assert_eq!(&edited.runs[0].key, key);
    assert_eq!(edited.runs[0].profile, "Work");
    let disabled = store
        .update(Change::Enable {
            id: id.clone(),
            enabled: false,
        })
        .unwrap();
    assert!(disabled.runs.is_empty());
    assert!(store.monitor.detail(key, None).is_none());
    let mut store = open();
    let off = store.monitor.refresh(false);
    assert_eq!(off.sources[0].state, "disabled");
    assert_eq!(off.sources[0].color, "teal");
    assert_eq!(off.sources[0].icon, "repo");
    assert!(off.runs.is_empty());
    let on = store
        .update(Change::Enable {
            id: id.clone(),
            enabled: true,
        })
        .unwrap();
    assert_eq!(&on.runs[0].key, key);

    let empty = store.update(Change::Remove { id }).unwrap();
    assert!(empty.sources.is_empty() && empty.runs.is_empty());
    assert!(open().profiles.is_empty());
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(fs::read_to_string(&store.file).unwrap(), "[]");
}

#[test]
fn invalid_changes_and_conflicts_are_non_destructive() {
    let dir = tempdir().unwrap();
    let mut store = Registry::open(dir.path(), false).unwrap();
    let first = store.select(fixture(&dir.path().join("a"))).unwrap();
    let second = store.select(fixture(&dir.path().join("b"))).unwrap();
    assert_eq!(
        store.update(add(&first.ticket, "Stale")).err(),
        Some("invalid")
    );
    assert_eq!(
        store.update(add(&second.ticket, " ")).err(),
        Some("invalid")
    );
    let mut invalid = add(&second.ticket, "Style");
    if let Change::Add { color, .. } = &mut invalid {
        *color = "not-a-palette-color".into();
    }
    assert_eq!(store.update(invalid).err(), Some("invalid"));
    let mut other = Registry::open(dir.path(), false).unwrap();
    store.update(add(&second.ticket, "Work")).unwrap();

    let selection = store.select(first.directory.clone()).unwrap();
    assert_eq!(
        store.update(add(&selection.ticket, "work")).err(),
        Some("duplicate_name")
    );
    let alternate = other.select(first.directory).unwrap();
    assert_eq!(
        other.update(add(&alternate.ticket, "Other")).err(),
        Some("changed")
    );
    assert!(other.monitor.refresh(false).sources.is_empty());
    fs::write(&store.file, "{").unwrap();
    assert_eq!(
        store.update(add(&selection.ticket, "Other")).err(),
        Some("settings")
    );
    assert_eq!(store.monitor.refresh(true).sources.len(), 1);
    assert_eq!(Registry::open(dir.path(), false).err(), Some("settings"));
    assert_eq!(fs::read_to_string(&store.file).unwrap(), "{");
}

#[test]
fn rechecks_the_selected_folder_on_confirmation() {
    let dir = tempdir().unwrap();
    let mut store = Registry::open(dir.path(), false).unwrap();
    let root = fixture(&dir.path().join(".codex"));
    let pending = store.select(root.clone()).unwrap();
    fs::rename(&root, dir.path().join("moved")).unwrap();
    assert_eq!(
        store.update(add(&pending.ticket, "Work")).err(),
        Some("missing")
    );
    assert!(!store.file.exists());
}

#[test]
fn separate_instances_cannot_overwrite_changes_or_query_disabled_sessions() {
    use std::{
        sync::{Arc, Barrier},
        thread,
    };

    let dir = tempdir().unwrap();
    let mut store = Registry::open(dir.path(), false).unwrap();
    let chosen = store.select(fixture(&dir.path().join("a"))).unwrap();
    let snapshot = store.update(add(&chosen.ticket, "A")).unwrap();
    let mut other = Registry::open(dir.path(), false).unwrap();
    other.snapshot(false, None).unwrap();
    let off = store
        .update(Change::Enable {
            id: snapshot.sources[0].id.clone(),
            enabled: false,
        })
        .unwrap();
    assert_eq!(other.current().err(), Some("changed"));
    let changed = other
        .snapshot(false, Some(snapshot.revision))
        .unwrap()
        .unwrap();
    assert!(changed.runs.is_empty());
    assert_eq!(changed.sources[0].state, "disabled");
    assert_eq!(changed.revision, off.revision);

    let barrier = Arc::new(Barrier::new(2));
    let jobs = [store, other]
        .into_iter()
        .enumerate()
        .map(|(index, mut store)| {
            let name = format!("source-{index}");
            let choice = store.select(fixture(&dir.path().join(&name))).unwrap();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                store.update(add(&choice.ticket, &name)).err()
            })
        })
        .collect::<Vec<_>>();
    let results = jobs
        .into_iter()
        .map(|job| job.join().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.iter().filter(|r| r.is_none()).count(), 1);
    assert!(results.contains(&Some("changed")));
    let mut saved = Registry::open(dir.path(), false).unwrap();
    assert_eq!(saved.profiles.len(), 2);
    assert_eq!(saved.monitor.refresh(false).runs.len(), 1);
}
