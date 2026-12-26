//! Read only the public conversation and command records in thread_history_1.sqlite.
use crate::links::Call;
use rusqlite::{params, Connection, Result, Row};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

const TEXT_BYTES: usize = 32 * 1024;
const OUTPUT_BYTES: usize = 8 * 1024;
const TRUNCATED: &str = " […]";

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub id: String,
    pub ordinal: i64,
    pub at: i64,
    pub kind: String,
    pub text: String,
    pub phase: Option<String>,
    pub output: Option<String>,
    pub cwd: Option<String>,
    pub status: Option<String>,
    pub exit: Option<i64>,
    pub duration: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub status: String,
    pub started: i64,
    pub ended: Option<i64>,
    pub duration: Option<i64>,
}

fn display(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_owned();
    }

    let end = value.floor_char_boundary(limit - TRUNCATED.len());
    format!("{}{TRUNCATED}", &value[..end])
}

fn visible(value: &Value, kind: &str) -> bool {
    value.get("type").is_none_or(|tag| tag == kind)
        && !matches!(
            value["role"].as_str(),
            Some("system" | "developer" | "reasoning")
        )
}

// Ignore broken JSON or conflicting type tags without logging private contents.
// Errors reading the database itself must still reach the caller.
fn item(row: &Row<'_>, column: usize, kind: &str) -> Result<Option<Value>> {
    let value = row.get_ref(column)?;
    let parsed = value
        .as_str()
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());

    Ok(parsed.filter(|v| visible(v, kind)))
}

fn user_text(item: &Value) -> Option<String> {
    let mut text = String::new();
    for block in item["content"].as_array()? {
        if !visible(block, "text") {
            continue;
        }
        let Some(part) = block["text"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };

        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(part);
        if text.len() > TEXT_BYTES {
            return Some(display(&text, TEXT_BYTES));
        }
    }

    (!text.is_empty()).then_some(text)
}

fn event(row: &Row<'_>) -> Result<Option<Event>> {
    let (Ok(id), Ok(ordinal), Ok(at)) = (
        row.get_ref(0)?.as_str(),
        row.get_ref(1)?.as_i64(),
        row.get_ref(2)?.as_i64(),
    ) else {
        return Ok(None);
    };
    if !(0..=8_640_000_000_000_000).contains(&at) {
        return Ok(None);
    }

    let kind: String = row.get(3)?;
    let Some(value) = item(row, 4, &kind)? else {
        return Ok(None);
    };

    let mut event = Event {
        id: id.into(),
        ordinal,
        at,
        kind: String::new(),
        text: String::new(),
        phase: None,
        output: None,
        cwd: None,
        status: None,
        exit: None,
        duration: None,
    };
    let field = |key: &str, limit| value[key].as_str().map(|s| display(s, limit));
    let text = match kind.as_str() {
        "userMessage" => {
            event.kind = "user".into();
            user_text(&value)
        }
        "agentMessage" => {
            event.kind = "assistant".into();
            event.phase = field("phase", 128);
            field("text", TEXT_BYTES)
        }
        "commandExecution" => {
            event.kind = "command".into();
            event.cwd = field("cwd", 4096);
            event.status = field("status", 128);
            event.exit = value["exitCode"].as_i64();
            event.duration = value["durationMs"].as_i64();
            event.output = field("aggregatedOutput", OUTPUT_BYTES);
            field("command", TEXT_BYTES)
        }
        _ => None,
    };
    let Some(text) = text else {
        return Ok(None);
    };
    event.text = text;
    Ok(Some(event))
}

/// Return the latest visible events before the exclusive cursor, oldest first.
pub fn events(
    db: &Connection,
    thread: &str,
    before: Option<i64>,
    limit: usize,
) -> Result<Vec<Event>> {
    let mut query = db.prepare(
        "SELECT item_id, rollout_ordinal, created_at_ms, item_type, item_json
         FROM thread_items
         WHERE thread_id = ?1 AND (?2 IS NULL OR rollout_ordinal < ?2)
           AND item_type IN ('userMessage', 'agentMessage', 'commandExecution')
         ORDER BY rollout_ordinal DESC",
    )?;
    let mut rows = query.query(params![thread, before])?;
    let mut page = Vec::new();

    // Apply the limit after decoding, so a bad row cannot hide the next page.
    while page.len() < limit {
        let Some(row) = rows.next()? else {
            break;
        };
        if let Some(event) = event(row)? {
            page.push(event);
        }
    }
    page.reverse();
    Ok(page)
}

pub fn latest(db: &Connection) -> Result<HashMap<String, Turn>> {
    let mut query = db.prepare(
        "SELECT thread_id, status, started_at, completed_at, duration_ms
         FROM thread_turns
         JOIN (
             SELECT thread_id, MAX(rollout_ordinal) AS rollout_ordinal
             FROM thread_turns GROUP BY thread_id
         ) USING (thread_id, rollout_ordinal)",
    )?;

    // Turn boundaries use seconds, unlike item timestamps and duration_ms.
    let turns = query.query_map([], |row| {
        let seconds = |i| -> Result<Option<i64>> {
            Ok(row
                .get::<_, Option<i64>>(i)?
                .map(|t| t.saturating_mul(1000)))
        };
        Ok((
            row.get(0)?,
            Turn {
                status: row.get(1)?,
                started: seconds(2)?.unwrap_or_default(),
                ended: seconds(3)?,
                duration: row.get(4)?,
            },
        ))
    })?;
    turns.collect()
}

/// Candidate commands only. The shell syntax and link evidence are checked in
/// [`crate::links::match_runs`] before a relationship can be shown.
pub(crate) struct Launch {
    pub rowid: i64,
    pub pending: bool,
    pub call: Call,
}

#[derive(Default)]
pub(crate) struct ItemBatch {
    pub launches: Vec<Launch>,
    pub updated: HashMap<String, i64>,
}

// Scan backwards so only candidates for the latest activity need to be
// checked against the feed's visibility rules. Older pending commands may
// still acquire a launch ID without getting a new rowid.
pub(crate) fn index_items(
    db: &Connection,
    after: i64,
    commands_after: i64,
    profile: &str,
) -> Result<ItemBatch> {
    let mut query = db.prepare(
        "SELECT thread_id, item_id, created_at_ms,
                CASE WHEN item_type = 'commandExecution' AND instr(item_json, 'codex2') > 0
                     THEN item_json END, rowid
         FROM thread_items
         WHERE rowid > ?1 AND (item_type = 'commandExecution'
             OR (rowid > ?2 AND item_type IN ('userMessage', 'agentMessage')))
         ORDER BY rowid DESC",
    )?;
    let mut candidate = db.prepare(
        "SELECT item_id, rollout_ordinal, created_at_ms, item_type, item_json
         FROM thread_items WHERE rowid = ?1",
    )?;
    let mut rows = query.query([commands_after, after])?;
    let mut batch = ItemBatch::default();

    while let Some(row) = rows.next()? {
        let (Ok(thread), Ok(at)) = (row.get_ref(0)?.as_str(), row.get_ref(2)?.as_i64()) else {
            continue;
        };
        let rowid: i64 = row.get(4)?;
        if rowid > after
            && batch.updated.get(thread).is_none_or(|last| at > *last)
            && candidate.query_row([rowid], event)?.is_some()
        {
            batch.updated.insert(thread.to_owned(), at);
        }

        let Some(value) = item(row, 3, "commandExecution")? else {
            continue;
        };
        let Some(command) = value["command"].as_str() else {
            continue;
        };
        let is_exec = command
            .split_once("codex2")
            .is_some_and(|(_, tail)| tail.contains("exec"));
        if !is_exec {
            continue;
        }

        // Match against the complete command. Only the startup banner is needed.
        let output = value["aggregatedOutput"].as_str().unwrap_or_default();
        batch.launches.push(Launch {
            rowid,
            pending: value["status"] == "inProgress",
            call: Call {
                parent_key: format!("{profile}:{thread}"),
                id: row.get(1)?,
                started_ms: at,
                cwd: value["cwd"].as_str().unwrap_or_default().into(),
                command: command.into(),
                output: output[..output.floor_char_boundary(OUTPUT_BYTES)].into(),
            },
        });
    }
    batch.launches.reverse();
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn history() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE thread_items (
                 thread_id TEXT, item_id TEXT, rollout_ordinal INTEGER,
                 created_at_ms INTEGER, item_type TEXT, item_json TEXT,
                 UNIQUE (thread_id, rollout_ordinal)
             );
             CREATE TABLE thread_turns (
                 thread_id TEXT, rollout_ordinal INTEGER, status TEXT,
                 started_at INTEGER, completed_at INTEGER, duration_ms INTEGER,
                 UNIQUE (thread_id, rollout_ordinal)
             );",
        )
        .unwrap();
        db
    }

    fn insert(db: &Connection, ordinal: i64, data: Value) {
        db.execute(
            "INSERT INTO thread_items VALUES ('root', ?1, ?2, ?3, ?4, ?5)",
            params![
                format!("item-{ordinal}"),
                ordinal,
                1000 + ordinal,
                data["type"].as_str().unwrap(),
                data.to_string(),
            ],
        )
        .unwrap();
    }

    #[test]
    fn cursor_counts_visible_events_only_and_keeps_original_order() {
        let db = history();
        insert(
            &db,
            1,
            json!({"type":"userMessage","content":[
                {"type":"text","text":"First"},
                {"type":"image","text":"private"},
                {"type":"reasoning","text":"private"},
                {"type":"text","role":"developer","text":"private"},
                {"type":"text","role":"system","text":"private"},
                {"type":"text","text":"<script>alert(1)</script>"}
            ]}),
        );
        insert(
            &db,
            12,
            json!({"type":"agentMessage","text":"Testing","phase":"commentary"}),
        );
        insert(
            &db,
            20,
            json!({"type":"commandExecution","command":"cargo test",
            "aggregatedOutput":"failed","cwd":"/sample","exitCode":1,"durationMs":243,"status":"failed"}),
        );
        insert(
            &db,
            30,
            json!({"type":"agentMessage","text":"Done","phase":"final_answer"}),
        );
        db.execute_batch(
            "INSERT INTO thread_items VALUES
                 ('root', 'bad', 31, 1031, 'agentMessage', '{'),
                 ('root', 'broken', 29, 1029, 'userMessage', '{\"content\":10}'),
                 ('elsewhere', 'other', 32, 1032, 'agentMessage', '{\"text\":\"other\"}');
             PRAGMA query_only = ON;",
        )
        .unwrap();

        let page = events(&db, "root", None, 2).unwrap();
        assert_eq!(page.len(), 2);
        let command = &page[0];
        assert_eq!(command.id, "item-20");
        assert_eq!(command.ordinal, 20);
        assert_eq!(command.at, 1020);
        assert_eq!(command.kind, "command");
        assert_eq!(command.text, "cargo test");
        assert_eq!(command.phase, None);
        assert_eq!(command.output.as_deref(), Some("failed"));
        assert_eq!(command.cwd.as_deref(), Some("/sample"));
        assert_eq!(command.status.as_deref(), Some("failed"));
        assert_eq!(command.exit, Some(1));
        assert_eq!(command.duration, Some(243));
        assert_eq!(page[1].phase.as_deref(), Some("final_answer"));

        let older = events(&db, "root", Some(command.ordinal), 2).unwrap();
        assert_eq!(older.len(), 2);
        assert_eq!(older[0].kind, "user");
        assert_eq!(older[0].text, "First\n<script>alert(1)</script>");
        assert_eq!(older[0].phase, None);
        assert_eq!(older[1].kind, "assistant");
        assert_eq!(older[1].text, "Testing");
        assert_eq!(older[1].phase.as_deref(), Some("commentary"));
        assert!(events(&db, "root", Some(1), 2).unwrap().is_empty());
        assert!(events(&db, "root", None, 0).unwrap().is_empty());
        assert!(events(&db, "missing", None, 2).unwrap().is_empty());
    }

    #[test]
    fn excludes_private_message_types_and_conflicting_tags() {
        let db = history();
        for (i, kind) in ["reasoning", "developerMessage", "systemMessage"]
            .iter()
            .enumerate()
        {
            insert(&db, i as i64, json!({"type":kind,"text":"private"}));
        }
        insert(
            &db,
            4,
            json!({"type":"agentMessage","role":"developer","text":"private"}),
        );
        insert(
            &db,
            5,
            json!({"type":"userMessage","content":[{"type":"system","text":"private"}]}),
        );
        db.execute_batch(
            "INSERT INTO thread_items VALUES
                ('root', 'conflict', 6, 1006, 'agentMessage', '{\"type\":\"reasoning\",\"text\":\"private\"}'),
                ('root', 'invalid', 7, 1007, 'agentMessage', CAST(x'ff' AS TEXT));
             PRAGMA query_only = ON;",
        )
        .unwrap();

        assert!(events(&db, "root", None, 10).unwrap().is_empty());
        assert!(index_items(&db, 0, 0, "desktop")
            .unwrap()
            .updated
            .is_empty());
    }

    #[test]
    fn activity_uses_the_latest_displayable_event_time() {
        let db = history();
        insert(&db, 3, json!({"type":"agentMessage","text":"visible"}));
        insert(&db, 2, json!({"type":"agentMessage","text":"older"}));
        insert(
            &db,
            4,
            json!({"type":"agentMessage","role":"developer","text":"private"}),
        );
        insert(&db, 5, json!({"type":"agentMessage","text":"bad time"}));
        db.execute_batch(
            "UPDATE thread_items SET created_at_ms = 9000000000000000 WHERE rollout_ordinal = 5;",
        )
        .unwrap();

        assert_eq!(
            index_items(&db, 0, 0, "desktop").unwrap().updated["root"],
            1003
        );
        assert_eq!(events(&db, "root", None, 10).unwrap().len(), 2);
    }

    #[test]
    fn latest_uses_ordinal_not_insertion_order_and_converts_only_seconds() {
        let db = history();
        db.execute_batch(
            "INSERT INTO thread_turns VALUES
                ('a', 91, 'inProgress', 1800000001, NULL, NULL),
                ('a', 90, 'completed', 1800000000, 1800000001, 987),
                ('b', 11, 'completed', 1700000000, 1700000002, 2123),
                ('c', 10, 'interrupted', NULL, NULL, NULL);
             PRAGMA query_only = ON;",
        )
        .unwrap();

        let turns = latest(&db).unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!(turns["a"].status, "inProgress");
        assert_eq!(turns["a"].started, 1_800_000_001_000);
        assert_eq!(turns["a"].ended, None);
        assert_eq!(turns["a"].duration, None);
        assert_eq!(turns["b"].ended, Some(1_700_000_002_000));
        assert_eq!(turns["b"].duration, Some(2123));
        assert_eq!(turns["c"].started, 0);
    }

    #[test]
    fn only_new_launch_candidates_keep_raw_commands_and_utf8_startup_prefixes() {
        let db = history();
        insert(
            &db,
            90,
            json!({"type":"commandExecution","command":"codex2 exec previous"}),
        );
        let cursor = db.last_insert_rowid();
        insert(
            &db,
            1,
            json!({"type":"agentMessage","text":"codex2 exec example"}),
        );
        insert(
            &db,
            2,
            json!({"type":"commandExecution","command":"cat trace","aggregatedOutput":"codex2 exec quoted"}),
        );
        insert(
            &db,
            3,
            json!({"type":"commandExecution","command":"exec codex2 --version"}),
        );
        db.execute_batch("INSERT INTO thread_items VALUES ('root','bad',4,1004,'commandExecution','codex2 exec {');").unwrap();

        let command = format!(
            r#""$HOME/.local/bin/codex2" exec "{}""#,
            "я".repeat(TEXT_BYTES)
        );
        let output = format!("{}💻", "a".repeat(OUTPUT_BYTES - 1));
        insert(
            &db,
            5,
            json!({"type":"commandExecution","command":command,"cwd":"/work","aggregatedOutput":output}),
        );
        db.execute_batch("PRAGMA query_only = ON;").unwrap();

        let fresh = index_items(&db, cursor, cursor, "desktop").unwrap();
        assert_eq!(fresh.updated["root"], 1005);
        let calls = fresh.launches;
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].call.parent_key, "desktop:root");
        assert_eq!(calls[0].call.id, "item-5");
        assert_eq!(calls[0].call.started_ms, 1005);
        assert_eq!(calls[0].call.cwd, "/work");
        assert_eq!(calls[0].call.command, command);
        assert_eq!(calls[0].call.output, &output[..OUTPUT_BYTES - 1]);
        let end = db.last_insert_rowid();
        let unchanged = index_items(&db, end, end, "desktop").unwrap();
        assert!(unchanged.updated.is_empty());
        assert!(unchanged.launches.is_empty());

        let page = events(&db, "root", Some(90), 1).unwrap();
        let event = &page[0];
        assert!(event.text.ends_with(TRUNCATED));
        assert!(event.text.len() <= TEXT_BYTES);
        let display_output = event.output.as_deref().unwrap();
        assert!(display_output.ends_with(TRUNCATED));
        assert!(display_output.len() <= OUTPUT_BYTES);
    }
}
