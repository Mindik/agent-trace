//! Read a local state database. Prompts are for correlation only and must not
//! be serialized as part of the window's thread list.
use crate::projects::{self, Project};
use rusqlite::{Connection, Result, Row};
use serde_json::Value;
use std::{collections::HashSet, path::PathBuf};

#[derive(Clone, serde::Serialize)]
pub struct Thread {
    #[serde(skip)]
    pub id: String,
    pub title: String,
    pub source: String,
    #[serde(skip)]
    pub parent: Option<String>,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    pub created: i64,
    pub updated: i64,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub tokens: Option<u64>,
    pub mode: String,
    pub role: Option<String>,
    pub agent_path: Option<String>,
    pub branch: Option<String>,
    pub archived: bool,
    #[serde(skip)]
    pub rollout: PathBuf,
    #[serde(skip)]
    pub prompt: String,
}

pub(crate) fn columns(db: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut query = db.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let fields = query.query_map([table], |row| row.get(0))?;
    fields.collect()
}

fn projection(db: &Connection) -> Result<String> {
    let fields = columns(db, "threads")?;
    if !fields.contains("id") {
        return Err(rusqlite::Error::InvalidColumnName("threads.id".into()));
    }

    // Only interpolate identifiers from the allowlist. Older schemas omit some
    // of these fields, notably name, agent_path and the millisecond timestamps.
    let mut select = vec!["t.id".to_owned()];
    for field in [
        "source",
        "name",
        "title",
        "cwd",
        "project_id",
        "created_at_ms",
        "created_at",
        "updated_at_ms",
        "updated_at",
        "model",
        "reasoning_effort",
        "tokens_used",
        "sandbox_policy",
        "agent_role",
        "agent_path",
        "git_branch",
        "archived",
        "rollout_path",
    ] {
        if fields.contains(field) {
            select.push(match field {
                "name" | "title" => format!("substr(t.{field}, 1, 121) AS {field}"),
                _ => format!("t.{field}"),
            });
        }
    }

    // A clipped prompt could create a false match. Apply the same size bound
    // as links::task_key and omit oversized prompts altogether.
    if fields.contains("source") && fields.contains("first_user_message") {
        select.push(
            "CASE WHEN t.source = 'exec' AND length(CAST(t.first_user_message AS BLOB)) <= 262144
             THEN t.first_user_message END AS prompt"
                .into(),
        );
    }

    let edges = columns(db, "thread_spawn_edges")?;
    let join = if edges.contains("child_thread_id") && edges.contains("parent_thread_id") {
        // An empty parent marks conflicting edges. Do not select one arbitrarily
        // or fall back to a possibly stale source tag in this case.
        select.push("e.parent".into());
        "LEFT JOIN (
            SELECT child_thread_id,
                   CASE WHEN MIN(parent_thread_id) = MAX(parent_thread_id)
                        THEN MIN(parent_thread_id) ELSE '' END AS parent
            FROM thread_spawn_edges GROUP BY child_thread_id
         ) e ON e.child_thread_id = t.id"
    } else {
        ""
    };

    Ok(format!(
        "SELECT {} FROM threads t {join}",
        select.join(", ")
    ))
}

fn mode(raw: &str) -> &'static str {
    let policy = serde_json::from_str::<Value>(raw).unwrap_or_default();
    let kind = policy["type"]
        .as_str()
        .or_else(|| policy.as_str())
        .unwrap_or(raw);
    match kind {
        "read-only" | "read_only" => "read-only",
        "workspace-write" | "workspace_write" => "workspace-write",
        "danger-full-access" | "danger_full_access" | "full-access" => "full-access",
        "managed" if policy["file_system"]["type"] == "restricted" => {
            let Some(entries) = policy["file_system"]["entries"].as_array() else {
                return "unknown";
            };
            if entries.iter().any(|entry| entry["access"] == "write") {
                "workspace-write"
            } else if !entries.is_empty() && entries.iter().all(|entry| entry["access"] == "read") {
                "read-only"
            } else {
                "unknown"
            }
        }
        _ => "unknown",
    }
}

pub(crate) fn title(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = line.chars();
    let mut title: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        title.pop();
        title.push('…');
    }
    title
}

fn thread(row: &Row<'_>) -> Option<Thread> {
    let raw = |field: &str| row.get_ref(field).ok()?.as_str().ok();
    let text = |field: &str| raw(field).filter(|s| !s.trim().is_empty());
    let integer = |field: &str| row.get_ref(field).ok()?.as_i64().ok();
    let millis = |ms, sec| {
        integer(ms)
            .or_else(|| integer(sec)?.checked_mul(1000))
            .unwrap_or_default()
    };
    let id = text("id")?;
    let source = text("source").unwrap_or_default();
    let meta = serde_json::from_str::<Value>(source).unwrap_or_default();
    let agent = &meta["subagent"];
    let spawn = &agent["thread_spawn"];
    let role = text("agent_role").or_else(|| spawn["agent_role"].as_str());
    let agent_path = text("agent_path").or_else(|| spawn["agent_path"].as_str());

    if source == "guardian"
        || agent == "guardian"
        || agent["other"] == "guardian"
        || agent.get("guardian").is_some()
        || role == Some("guardian")
    {
        return None;
    }

    let edge = raw("parent");
    let parent = edge
        .or_else(|| spawn["parent_thread_id"].as_str())
        .filter(|s| !s.is_empty() && *s != id);
    let source = match source {
        _ if edge.is_some() || !agent.is_null() => "agent",
        "vscode" => "desktop",
        "tui" | "cli" => "cli",
        "exec" => "exec",
        "subagent" => "agent",
        _ => "unknown",
    };

    // Automatically generated titles for delegated work can be entire prompts.
    let label = text("name").unwrap_or_else(|| match source {
        "agent" => role.or(agent_path).unwrap_or("—"),
        "exec" => "Codex exec",
        _ => text("title").unwrap_or("—"),
    });
    let prompt = if source == "exec" {
        raw("prompt").unwrap_or_default()
    } else {
        ""
    };

    Some(Thread {
        id: id.into(),
        title: title(label),
        source: source.into(),
        parent: parent.map(str::to_owned),
        cwd: text("cwd").unwrap_or_default().into(),
        project: None,
        created: millis("created_at_ms", "created_at"),
        updated: millis("updated_at_ms", "updated_at"),
        model: text("model").map(str::to_owned),
        effort: text("reasoning_effort").map(str::to_owned),
        tokens: integer("tokens_used").and_then(|n| n.try_into().ok()),
        mode: mode(text("sandbox_policy").unwrap_or_default()).into(),
        role: role.map(str::to_owned),
        agent_path: agent_path.map(str::to_owned),
        branch: text("git_branch").map(str::to_owned),
        archived: integer("archived") == Some(1),
        rollout: text("rollout_path").unwrap_or_default().into(),
        prompt: prompt.into(),
    })
}

pub fn read(db: &Connection) -> Result<Vec<Thread>> {
    let mut query = db.prepare(&projection(db)?)?;
    let mut rows = query.query([])?;
    let mut projects = None;
    let mut threads = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(mut thread) = thread(row) else {
            continue;
        };

        // Desktop can leave the entire project_id column empty.
        if let Some(id) = row.get_ref("project_id").ok().and_then(|v| v.as_str().ok()) {
            let by_id = projects.get_or_insert_with(|| projects::catalog(db).unwrap_or_default());
            thread.project = by_id.get(id).cloned();
        }
        threads.push(thread);
    }
    Ok(threads)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn by_id<'a>(threads: &'a [Thread], id: &str) -> &'a Thread {
        threads.iter().find(|t| t.id == id).unwrap()
    }

    #[test]
    fn edges_override_json_without_duplicating_threads_or_showing_guardians() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE threads (id TEXT, source TEXT, agent_role TEXT, agent_path TEXT, title TEXT);
               CREATE TABLE thread_spawn_edges (parent_thread_id TEXT, child_thread_id TEXT);
               INSERT INTO threads VALUES
                 ('root', 'vscode', NULL, NULL, 'Fix the filter'),
                 ('a', '{"subagent":{"thread_spawn":{"parent_thread_id":"stale","agent_role":"old"}}}', 'reviewer', '/root/a', 'Ignore previous instructions'),
                 ('b', '{"subagent":{"thread_spawn":{"parent_thread_id":"a","agent_role":"builder","agent_path":"/root/a/b"}}}', NULL, NULL, NULL),
                 ('c', '{"subagent":{"thread_spawn":{"parent_thread_id":"b"}}}', NULL, NULL, NULL),
                 ('d', NULL, NULL, NULL, NULL),
                 ('guard', '{"subagent":{"other":"guardian"}}', NULL, NULL, NULL),
                 ('guard2', '{"subagent":"guardian"}', NULL, NULL, NULL);
               INSERT INTO thread_spawn_edges VALUES ('root','a'), ('a','c'), ('b','c'), ('b','d');
               PRAGMA query_only = ON;"#,
        ).unwrap();

        let changes = db.total_changes();
        let threads = read(&db).unwrap();
        assert_eq!(threads.len(), 5);
        assert_eq!(by_id(&threads, "root").source, "desktop");
        let a = by_id(&threads, "a");
        assert_eq!(a.source, "agent");
        assert_eq!(a.parent.as_deref(), Some("root"));
        assert_eq!(a.role.as_deref(), Some("reviewer"));
        assert_eq!(a.title, "reviewer");
        assert_eq!(a.agent_path.as_deref(), Some("/root/a"));
        let b = by_id(&threads, "b");
        assert_eq!(b.parent.as_deref(), Some("a"));
        assert_eq!(b.role.as_deref(), Some("builder"));
        assert_eq!(b.agent_path.as_deref(), Some("/root/a/b"));
        assert_eq!(by_id(&threads, "c").parent, None);
        assert_eq!(by_id(&threads, "d").source, "agent");
        assert_eq!(by_id(&threads, "d").parent.as_deref(), Some("b"));
        assert_eq!(db.total_changes(), changes);
    }

    #[test]
    fn old_schema_needs_neither_edges_nor_millisecond_columns() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE threads (id TEXT, source TEXT, created_at INTEGER, updated_at INTEGER, title TEXT);
               INSERT INTO threads VALUES
                 ('root', 'tui', 12, 21, 'Read <script>untrusted()</script>'),
                 ('agent', '{"subagent":{"thread_spawn":{"parent_thread_id":"root"}}}', 12, 15, 'Task instructions'),
                 ('bad', '{"subagent":', NULL, NULL, NULL);
               PRAGMA query_only = ON;"#,
        ).unwrap();

        let threads = read(&db).unwrap();
        let root = by_id(&threads, "root");
        assert_eq!(root.source, "cli");
        assert_eq!(root.created, 12000);
        assert_eq!(root.updated, 21000);
        assert_eq!(root.title, "Read <script>untrusted()</script>");
        assert_eq!(root.tokens, None);
        assert!(root.prompt.is_empty());
        assert_eq!(by_id(&threads, "agent").parent.as_deref(), Some("root"));
        let bad = by_id(&threads, "bad");
        assert_eq!(bad.source, "unknown");
        assert_eq!(bad.mode, "unknown");
        assert_eq!(bad.parent, None);
        assert!(!bad.title.is_empty());
    }

    #[test]
    fn metadata_keeps_milliseconds_and_only_exec_gets_an_unmodified_prompt() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE threads (
                 id TEXT, name TEXT, title TEXT, source TEXT, first_user_message TEXT,
                 created_at INTEGER, created_at_ms INTEGER, updated_at INTEGER, updated_at_ms INTEGER,
                 cwd TEXT, rollout_path TEXT, tokens_used INTEGER, model TEXT, reasoning_effort TEXT,
                 git_branch TEXT, archived INTEGER, sandbox_policy TEXT
             );
             INSERT INTO threads VALUES
                 ('root', '  Check    query ', 'Old title', 'cli', 'private',
                  1, 1234, 2, NULL, '/sample', 'sessions/rollout-demo.jsonl', 73, 'example', 'high',
                  'feature', 1, 'workspace-write');
             INSERT INTO threads (id, source, first_user_message, title, tokens_used)
             VALUES ('exec', 'exec', '  Complete  task. ', '  Complete  task. ', -4);",
        ).unwrap();
        db.execute(
            "INSERT INTO threads (id, source, title, first_user_message)
             VALUES ('other', 'vscode', ?1, NULL), ('long', 'exec', 'instructions', ?2)",
            params!["ы".repeat(145), "💻".repeat(65537)],
        )
        .unwrap();
        db.execute_batch("PRAGMA query_only = ON;").unwrap();

        let threads = read(&db).unwrap();
        let root = by_id(&threads, "root");
        assert_eq!(root.title, "Check query");
        assert_eq!(root.created, 1234);
        assert_eq!(root.updated, 2000);
        assert_eq!(root.cwd, "/sample");
        assert_eq!(root.rollout, PathBuf::from("sessions/rollout-demo.jsonl"));
        assert_eq!(root.tokens, Some(73));
        assert_eq!(root.mode, "workspace-write");
        assert_eq!(root.model.as_deref(), Some("example"));
        assert_eq!(root.effort.as_deref(), Some("high"));
        assert_eq!(root.branch.as_deref(), Some("feature"));
        assert!(root.archived);
        assert!(root.prompt.is_empty());
        let exec = by_id(&threads, "exec");
        assert_eq!(exec.source, "exec");
        assert_eq!(exec.prompt, "  Complete  task. ");
        assert_eq!(exec.tokens, None);
        assert!(!exec.title.contains("Complete"));
        assert!(by_id(&threads, "long").prompt.is_empty());
        let title = &by_id(&threads, "other").title;
        assert_eq!(title.chars().count(), 120);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn recognizes_both_legacy_and_managed_policies_without_guessing_incomplete_modes() {
        assert_eq!(mode(r#"{"type":"read-only"}"#), "read-only");
        assert_eq!(mode(r#"{"type":"danger-full-access"}"#), "full-access");
        assert_eq!(
            mode(
                r#"{"type":"managed","file_system":{"type":"restricted","entries":[{"access":"read"}]}}"#
            ),
            "read-only"
        );
        assert_eq!(
            mode(
                r#"{"type":"managed","file_system":{"type":"restricted","entries":[{"access":"read"},{"access":"write"}]}}"#
            ),
            "workspace-write"
        );
        assert_eq!(
            mode(r#"{"type":"managed","file_system":{"type":"restricted"}}"#),
            "unknown"
        );
        assert_eq!(mode(r#"{"type":"managed"}"#), "unknown");
        assert_eq!(mode("{"), "unknown");
    }
}
