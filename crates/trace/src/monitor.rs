//! Read-only profile boundary. Only resolved keys, never paths, come from the webview.
use crate::{catalog, history, links, receipts, rollout};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";
const PAGE: usize = 80;

#[derive(Clone, Serialize)]
pub struct Source {
    pub name: String,
    pub directory: PathBuf,
    pub state: &'static str,
}

#[derive(Clone, Serialize)]
pub struct Session {
    pub key: String,
    pub profile: String,
    pub parent: Option<String>,
    pub evidence: Option<&'static str>,
    pub turn: Option<history::Turn>,
    #[serde(flatten)]
    pub thread: catalog::Thread,
}

#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    pub revision: u64,
    pub sources: Vec<Source>,
    pub runs: Vec<Session>,
}

#[derive(Serialize)]
pub struct NodeMetrics {
    pub context: Option<rollout::Context>,
    pub settings: Vec<rollout::Setting>,
}

#[derive(Serialize)]
pub struct Detail {
    pub events: Vec<history::Event>,
    pub more: bool,
    pub available: bool,
    pub context: Option<rollout::Context>,
    pub handoffs: Vec<rollout::Handoff>,
    pub settings: Vec<rollout::Setting>,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    length: u64,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn stamp(path: &Path) -> Option<Stamp> {
    file_stamp(path.symlink_metadata().ok()?)
}

fn file_stamp(file: std::fs::Metadata) -> Option<Stamp> {
    if !file.is_file() {
        return None;
    }
    Some(Stamp {
        modified: file.modified().ok()?,
        length: file.len(),
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (file.dev(), file.ino())
        },
    })
}

fn database(root: &Path, name: &str) -> rusqlite::Result<Connection> {
    let path = root.join(name);
    // SQLite can open adjacent WAL, journal and shared-memory files by itself.
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let entry = root.join(format!("{name}{suffix}"));
        if entry.symlink_metadata().is_ok_and(|m| !m.is_file()) {
            return Err(rusqlite::Error::InvalidPath(entry));
        }
    }

    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_millis(250))?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
    Ok(db)
}

#[derive(Default)]
struct Index {
    after: i64,
    launches: Vec<history::Launch>,
    updated: HashMap<String, i64>,
}

impl Index {
    fn update(&mut self, db: &Connection, name: &str) -> rusqlite::Result<()> {
        let end: i64 = db.query_row(
            "SELECT COALESCE(MAX(rowid),0) FROM thread_items",
            [],
            |row| row.get(0),
        )?;
        if end < self.after {
            *self = Self::default();
        }

        // Completed output can be appended in place, keeping the original rowid.
        let commands_after = self
            .launches
            .iter()
            .filter(|l| l.pending)
            .map(|l| l.rowid.saturating_sub(1))
            .min()
            .unwrap_or(self.after);
        let fresh = history::index_items(db, self.after, commands_after, name)?;
        self.launches.retain(|l| l.rowid <= commands_after);
        self.launches.extend(fresh.launches);
        for (id, at) in fresh.updated {
            let last = self.updated.entry(id).or_insert(at);
            *last = (*last).max(at);
        }
        self.after = end;
        Ok(())
    }
}

struct Profile {
    source: Source,
    stamps: Vec<Option<Stamp>>,
    index: Index,
}

impl Profile {
    fn changed(&mut self, disabled: bool, force: bool) -> bool {
        if disabled {
            let changed = self.source.state != "disabled";
            self.source.state = "disabled";
            self.stamps.clear();
            self.index = Index::default();
            return changed;
        }

        let dir = &self.source.directory;
        let stamps: Vec<_> = [
            STATE,
            "state_5.sqlite-wal",
            HISTORY,
            "thread_history_1.sqlite-wal",
        ]
        .map(|file| stamp(&dir.join(file)))
        .into();
        if force || self.stamps.get(2) != stamps.get(2) {
            self.index = Index::default();
        }

        let changed = force
            || stamps != self.stamps
            || matches!(self.source.state, "unavailable" | "partial");
        self.stamps = stamps;
        if changed {
            self.source.state = "pending";
        }
        changed
    }

    fn fetch(&mut self, sessions: &mut Vec<Session>, calls: &mut Vec<links::Call>) {
        if self.source.state == "disabled" {
            return;
        }

        let root = &self.source.directory;
        let name = &self.source.name;
        let Ok(threads) = database(root, STATE).and_then(|db| catalog::read(&db)) else {
            self.source.state = if root.join(STATE).exists() {
                "unavailable"
            } else {
                "missing"
            };
            return;
        };

        let turns = database(root, HISTORY).and_then(|db| {
            let transaction = db.unchecked_transaction()?;
            self.index.update(&transaction, name)?;
            let turns = history::latest(&transaction)?;
            transaction.commit()?;
            Ok(turns)
        });
        self.source.state = if turns.is_ok() { "ready" } else { "partial" };
        if turns.is_ok() {
            calls.extend(self.index.launches.iter().map(|l| l.call.clone()));
        }
        let mut turns = turns.unwrap_or_default();
        for mut thread in threads {
            if self.source.state == "ready" {
                if let Some(&last) = self.index.updated.get(&thread.id) {
                    thread.updated = thread.updated.max(last);
                }
            }
            sessions.push(Session {
                key: format!("{name}:{}", thread.id),
                profile: name.clone(),
                parent: thread.parent.as_ref().map(|id| format!("{name}:{id}")),
                evidence: thread.parent.as_ref().map(|_| "native"),
                turn: turns.remove(&thread.id),
                thread,
            });
        }
    }
}

pub struct Monitor {
    receipts: receipts::Store,
    profiles: Vec<Profile>,
    snapshot: Snapshot,
    selected: Option<(String, Vec<Option<Stamp>>)>,
}

impl Monitor {
    pub fn local() -> Self {
        let roots = match env::var_os("AGENT_TRACE_PROFILES") {
            Some(value) => env::split_paths(&value).collect(),
            None => env::home_dir()
                .map(|home| vec![home.join(".codex"), home.join(".codex-cli")])
                .unwrap_or_default(),
        };
        Self::new(roots).with_receipts(receipts::directory())
    }

    pub fn with_receipts(mut self, directory: Option<PathBuf>) -> Self {
        self.receipts = receipts::Store::new(directory);
        self
    }

    pub fn new(roots: Vec<PathBuf>) -> Self {
        let mut seen = HashSet::new();
        let profiles = roots
            .into_iter()
            .filter(|p| p.is_absolute())
            .enumerate()
            .filter_map(|(i, root)| {
                let directory = root.canonicalize().unwrap_or(root);
                if !seen.insert(directory.clone()) {
                    return None;
                }
                let name = match i {
                    0 => "Desktop".to_owned(),
                    1 => "codex2".to_owned(),
                    _ => format!("CLI {}", i + 1),
                };
                Some(Profile {
                    source: Source {
                        name,
                        directory,
                        state: "pending",
                    },
                    stamps: Vec::new(),
                    index: Index::default(),
                })
            })
            .collect();
        Self {
            profiles,
            receipts: receipts::Store::default(),
            snapshot: Snapshot::default(),
            selected: None,
        }
    }

    pub fn refresh(&mut self, disabled: &[String], force: bool) -> &Snapshot {
        let mut changed = self.snapshot.revision == 0;
        changed |= self.receipts.refresh(force);
        for profile in &mut self.profiles {
            let off = disabled
                .iter()
                .any(|key| Path::new(key) == profile.source.directory);
            changed |= profile.changed(off, force);
        }
        if !changed {
            if let Some((key, prior)) = &self.selected {
                let latest = self.journals(key);
                if latest != *prior {
                    self.snapshot.revision += 1;
                    self.selected = Some((key.clone(), latest));
                }
            }
            return &self.snapshot;
        }

        let mut runs = Vec::new();
        let mut calls = Vec::new();
        for profile in &mut self.profiles {
            profile.fetch(&mut runs, &mut calls);
        }
        connect(&mut runs, &calls, &self.receipts.rows);
        runs.sort_by_key(|s| std::cmp::Reverse(s.thread.updated));
        self.snapshot = Snapshot {
            revision: self.snapshot.revision + 1,
            sources: self.profiles.iter().map(|p| p.source.clone()).collect(),
            runs,
        };
        &self.snapshot
    }

    // Only watch the selected session and the native parent supplying its handoffs.
    // The profile databases may not change when Codex appends a rollout record.
    fn journals(&self, key: &str) -> Vec<Option<Stamp>> {
        let find = |name: &str| self.snapshot.runs.iter().find(|s| s.key == name);
        let Some(session) = find(key) else {
            return vec![];
        };
        let parent = session
            .parent
            .as_deref()
            .filter(|_| session.evidence == Some("native"))
            .and_then(find);
        std::iter::once(session)
            .chain(parent)
            .map(|s| {
                let profile = self.snapshot.sources.iter().find(|p| p.name == s.profile)?;
                let fd = rollout::open_log(&profile.directory, &s.thread.rollout, &s.thread.id)?;
                file_stamp(fd.metadata().ok()?)
            })
            .collect()
    }

    // Bound a webview request and do not read messages or commands for graph nodes.
    pub fn metrics(&self, keys: &[String]) -> HashMap<String, NodeMetrics> {
        let mut result = HashMap::new();
        let wanted: HashSet<_> = keys.iter().take(12).collect();
        for profile in self
            .snapshot
            .sources
            .iter()
            .filter(|s| matches!(s.state, "ready" | "partial"))
        {
            let root = &profile.directory;
            let mut db = None;
            for session in self
                .snapshot
                .runs
                .iter()
                .filter(|s| s.profile == profile.name && wanted.contains(&s.key))
            {
                let t = &session.thread;
                let context = rollout::usage(root, &t.rollout, &t.id);
                let mut settings = db
                    .get_or_insert_with(|| database(root, HISTORY).ok())
                    .as_ref()
                    .map(|db| rollout::settings(db, &t.id, root, &t.rollout))
                    .unwrap_or_default();
                for turn in &mut settings {
                    turn.cwd = None;
                }
                settings.dedup_by(|a, b| {
                    a.model == b.model && a.effort == b.effort && a.at > 0 && b.at > 0
                });
                result.insert(session.key.clone(), NodeMetrics { context, settings });
            }
        }
        result
    }

    pub fn detail(&mut self, key: &str, before: Option<i64>) -> Option<Detail> {
        let session = self.snapshot.runs.iter().find(|s| s.key == key)?;
        let profile = self
            .snapshot
            .sources
            .iter()
            .find(|p| p.name == session.profile)?;
        let root = &profile.directory;
        if before.is_none() {
            self.selected = Some((session.key.clone(), self.journals(key)));
        }
        let path = &session.thread.rollout;
        let thread = &session.thread.id;
        let db = database(root, HISTORY);
        let page = db
            .as_ref()
            .ok()
            .and_then(|db| history::events(db, thread, before, PAGE + 1).ok());
        let available = page.is_some();
        let mut events = page.unwrap_or_default();
        let more = events.len() > PAGE;
        if more {
            events.remove(0);
        }

        let mut detail = Detail {
            events,
            more,
            available,
            context: None,
            handoffs: vec![],
            settings: vec![],
        };
        if before.is_none() {
            detail.context = rollout::usage(root, path, thread);
            detail.handoffs = rollout::handoffs(root, path, thread, 100);
            if let Ok(db) = db {
                detail.settings = rollout::settings(&db, thread, root, path);
            }
            if let (Some("native"), Some(recipient), Some(parent_key)) = (
                session.evidence,
                &session.thread.agent_path,
                &session.parent,
            ) {
                if let Some(parent) = self.snapshot.runs.iter().find(|s| &s.key == parent_key) {
                    let received =
                        rollout::handoffs(root, &parent.thread.rollout, &parent.thread.id, 150)
                            .into_iter()
                            .filter(|h| h.to == *recipient || h.from == *recipient);
                    detail.handoffs.extend(received);
                }
            }
        }
        Some(detail)
    }
}

fn connect(sessions: &mut [Session], calls: &[links::Call], receipts: &[receipts::Receipt]) {
    let positions: HashMap<_, _> = sessions
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key.clone(), i))
        .collect();
    let exec: Vec<_> = sessions
        .iter_mut()
        .filter(|s| s.thread.source == "exec")
        .map(|s| links::Run {
            key: s.key.clone(),
            id: s.thread.id.clone(),
            cwd: s.thread.cwd.clone(),
            started_ms: s.thread.created,
            prompt: std::mem::take(&mut s.thread.prompt),
        })
        .collect();
    let matches = links::match_with_headers(&exec, calls);
    for link in matches.links {
        let child = &mut sessions[positions[&link.child_key]];
        if child.parent.is_none() {
            child.parent = Some(link.parent_key);
            child.evidence = Some(if link.confirmed { "id" } else { "probable" });
        }
    }

    // A launcher receipt takes precedence over prompt similarity. A pair of
    // contradictory direct observations, or a duplicate ID, is not proof.
    if !receipts.is_empty() {
        let mut unique = HashMap::new();
        for (i, s) in sessions.iter().enumerate() {
            unique
                .entry(s.thread.id.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some(i));
        }

        let mut claims = HashMap::new();
        for record in receipts {
            let Some(&Some(child)) = unique.get(&record.child_id) else {
                continue;
            };
            // Count conflicts before resolving parents: one may be disabled.
            let parent = unique.get(&record.parent_id).copied().flatten();
            let run = &sessions[child].thread;
            if run.source != "exec"
                || !(-5000..=120000).contains(&run.created.saturating_sub(record.started_ms))
            {
                continue;
            }
            claims
                .entry(child)
                .and_modify(|v| *v = None)
                .or_insert(parent);
        }
        for (idx, claim) in claims {
            let parent = claim.map(|p| sessions[p].key.clone());
            let session = &mut sessions[idx];
            if matches
                .direct_parents
                .get(session.key.as_str())
                .is_some_and(|observed| *observed != parent.as_deref())
            {
                session.parent = None;
                session.evidence = None;
            } else {
                session.evidence = parent.as_ref().map(|_| "recorded");
                session.parent = parent;
            }
        }
    }

    // Treat missing parents as roots. Drop cycles rather than hiding a subtree.
    for start in 0..sessions.len() {
        let mut path = HashSet::new();
        let mut cur = start;
        while let Some(parent) = &sessions[cur].parent {
            if !path.insert(cur) {
                for &index in &path {
                    sessions[index].parent = None;
                    sessions[index].evidence = None;
                }
                break;
            }
            let Some(&next) = positions.get(parent) else {
                sessions[cur].parent = None;
                sessions[cur].evidence = None;
                break;
            };
            cur = next;
        }
    }
}
