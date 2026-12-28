//! Narrow, read-only projections of Codex session logs. Never return a raw event.

use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const USAGE_BYTES: usize = 1024 * 1024;
const HANDOFF_BYTES: usize = 4 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 256 * 1024;
const TURN_BYTES: u64 = 300 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Context {
    pub used: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Setting {
    pub at: i64,
    pub ordinal: i64,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Handoff {
    pub timestamp: String,
    pub from: String,
    pub to: String,
    pub text: String,
}

fn rollout_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(".jsonl"))
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    agent_path: Option<String>,
    parent_thread_id: Option<String>,
    forked_from_id: Option<String>,
    subagent_history_start_ordinal: Option<usize>,
}

/// Returns the validated handle. Seek explicitly before reading from it.
pub(crate) fn open_log(profile: &Path, rollout: &Path, thread: &str) -> Option<File> {
    checked_log(profile, rollout, thread).map(|(file, _)| file)
}

fn checked_log(profile: &Path, rollout: &Path, thread: &str) -> Option<(File, Meta)> {
    if thread.trim().is_empty() {
        return None;
    }

    let profile = profile.canonicalize().ok()?;
    let path = profile.join(rollout).canonicalize().ok()?;
    let inside = path.starts_with(profile.join("sessions"))
        || path.starts_with(profile.join("archived_sessions"));
    if !inside || !rollout_name(rollout) || !rollout_name(&path) || !path.is_file() {
        return None;
    }

    let file = File::open(&path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || path.canonicalize().ok()? != path {
        return None;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        // If the path was swapped while opening it, don't consume that descriptor.
        let current = path.metadata().ok()?;
        if metadata.dev() != current.dev() || metadata.ino() != current.ino() {
            return None;
        }
    }

    // A valid in-profile path can still belong to another session. Validate
    // the first complete row on the exact descriptor used by all later reads.
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "type")]
        kind: String,
        payload: Meta,
    }
    let mut line = Vec::new();
    BufReader::new((&file).take(MAX_EVENT_BYTES as u64))
        .read_until(b'\n', &mut line)
        .ok()?;
    if !line.ends_with(b"\n") {
        return None;
    }
    let header: Header = serde_json::from_slice(&line).ok()?;
    if header.kind != "session_meta" || header.payload.id != thread {
        return None;
    }

    Some((file, header.payload))
}

/// One entry per indexed turn, oldest first. Missing evidence stays unknown
/// even if both neighbouring turns used the same settings.
pub fn settings(db: &Connection, thread: &str, profile: &Path, rollout: &Path) -> Vec<Setting> {
    // Some indexes only record the start offset. The byte cap and turn ID
    // check apply even when there is no end column.
    let turns = |end: &str| {
        db.prepare(&format!(
            "SELECT rollout_ordinal, started_at, turn_id, rollout_byte_offset, {end}
             FROM thread_turns WHERE thread_id = ?1 ORDER BY rollout_ordinal DESC LIMIT 500"
        ))
    };
    let Ok(mut query) = turns("rollout_end_byte_offset").or_else(|_| turns("NULL")) else {
        return Vec::new();
    };
    let Ok(mut rows) = query.query([thread]) else {
        return Vec::new();
    };

    let mut log = open_log(profile, rollout, thread);
    let mut result = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let Ok(ordinal) = row.get(0) else {
            continue;
        };
        let at = row
            .get::<_, i64>(1)
            .unwrap_or_default()
            .saturating_mul(1000);
        let payload = log.as_mut().and_then(|file| {
            let id = row.get_ref(2).ok()?.as_str().ok()?;
            let start = row.get(3).ok()?;
            let end = row.get(4).ok()?;
            turn_context(file, id, start, end)
        });
        let field = |key: &str, max| {
            payload.as_ref()?[key]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= max)
                .map(str::to_owned)
        };
        result.push(Setting {
            at,
            ordinal,
            model: field("model", 256),
            effort: field("effort", 128),
            cwd: field("cwd", 4096),
        });
    }

    result.reverse();
    result
}

fn turn_context(file: &mut File, id: &str, start: u64, end: Option<u64>) -> Option<Value> {
    if id.is_empty() {
        return None;
    }
    // An active turn may not have an end offset yet.
    let bytes = match end {
        Some(end) => end.checked_sub(start)?.min(TURN_BYTES),
        None => TURN_BYTES,
    };
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut reader = BufReader::new(file.take(bytes));
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        if line.len() > MAX_EVENT_BYTES
            || !std::str::from_utf8(&line).is_ok_and(|s| s.contains("\"turn_context\""))
        {
            continue;
        }

        let Ok(mut row) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if row["type"] == "turn_context" && row["payload"]["turn_id"] == id {
            return Some(row["payload"].take());
        }
    }
}

struct Tail {
    bytes: Vec<u8>,
    start: usize,
    agent: Option<String>,
}

impl Tail {
    fn read(profile: &Path, rollout: &Path, thread: &str, max_bytes: usize) -> Option<Self> {
        let (mut file, meta) = checked_log(profile, rollout, thread)?;
        let size = file.metadata().ok()?.len();

        let offset = size.saturating_sub(max_bytes as u64);
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut bytes = vec![0; (size - offset) as usize];
        file.read_exact(&mut bytes).ok()?;

        // A fork's ordinal counts physical rows starting at session_meta = 0.
        // On a clipped tail, discard its first fragment. The remaining relative
        // ordinals are a conservative lower bound. A record with our own thread
        // ID also proves we are already past the inherited prefix.
        let needs_marker =
            meta.forked_from_id.is_some() && meta.subagent_history_start_ordinal.is_none();
        let first = match meta.subagent_history_start_ordinal {
            Some(ordinal) => ordinal,
            None if needs_marker => usize::MAX,
            None => 0,
        };
        let clipped = offset > 0;
        let mut start = 0;
        for (index, line) in bytes
            .split_inclusive(|b| *b == b'\n')
            .take(first.max(usize::from(clipped)))
            .enumerate()
        {
            start += line.len();
            if (clipped || needs_marker) && index > 0 && own_usage_record(line, thread) {
                break;
            }
        }

        let agent = meta
            .agent_path
            .or_else(|| meta.parent_thread_id.is_none().then(|| "/root".into()));
        Some(Self {
            bytes,
            start,
            agent,
        })
    }

    fn newest(&self) -> impl Iterator<Item = &str> {
        self.bytes[self.start..]
            .rsplit(|b| *b == b'\n')
            .filter(|line| !line.is_empty() && line.len() <= MAX_EVENT_BYTES)
            .filter_map(|line| std::str::from_utf8(line).ok())
    }
}

fn own_usage_record(line: &[u8], id: &str) -> bool {
    if line.len() > MAX_EVENT_BYTES
        || !std::str::from_utf8(line).is_ok_and(|s| s.contains("\"token_usage_record\""))
    {
        return false;
    }

    serde_json::from_slice::<Value>(line)
        .is_ok_and(|row| row["type"] == "token_usage_record" && row["payload"]["thread_id"] == id)
}

/// Estimate the last observed context, distinct from cumulative session usage.
pub fn usage(profile: &Path, rollout: &Path, thread: &str) -> Option<Context> {
    let tail = Tail::read(profile, rollout, thread, USAGE_BYTES)?;
    let result = tail.newest().find_map(|line| {
        if !line.contains("\"token_count\"") {
            return None;
        }

        let row: Value = serde_json::from_str(line).ok()?;
        if row["type"] != "event_msg" || row["payload"]["type"] != "token_count" {
            return None;
        }

        let info = &row["payload"]["info"];
        let limit = info["model_context_window"].as_u64()?;
        let used = info["last_token_usage"]["total_tokens"].as_u64()?;
        (limit > 0).then_some(Context { used, limit })
    });
    result
}

/// Recent explicit inter-agent messages, in chronological order.
pub fn handoffs(profile: &Path, rollout: &Path, thread: &str, limit: usize) -> Vec<Handoff> {
    if limit == 0 {
        return Vec::new();
    }
    let Some(tail) = Tail::read(profile, rollout, thread, HANDOFF_BYTES) else {
        return Vec::new();
    };

    let mut messages: Vec<_> = tail
        .newest()
        .filter_map(|line| handoff(line, tail.agent.as_deref()))
        .take(limit)
        .collect();
    messages.reverse();
    messages
}

fn handoff(line: &str, agent: Option<&str>) -> Option<Handoff> {
    if !line.contains("\"agent_message\"") && !line.contains("\"function_call\"") {
        return None;
    }

    let row: Value = serde_json::from_str(line).ok()?;
    if row["type"] != "response_item" {
        return None;
    }

    let timestamp = row["timestamp"].as_str()?.to_owned();
    let item = &row["payload"];
    let (from, to, text) = match item["type"].as_str()? {
        "function_call" if item["namespace"] == "collaboration" => {
            let from = agent?;
            let args: Value = serde_json::from_str(item["arguments"].as_str()?).ok()?;
            let target = match item["name"].as_str()? {
                "spawn_agent" => args["task_name"].as_str()?,
                "send_message" | "followup_task" => args["target"].as_str()?,
                _ => return None,
            };
            if target.is_empty() || item["status"] == "failed" {
                return None;
            }

            let to = if target.starts_with('/') {
                target.to_owned()
            } else {
                format!("{from}/{target}")
            };
            (from.to_owned(), to, args["message"].as_str()?.to_owned())
        }
        "agent_message" => {
            let from = item["author"].as_str()?;
            let to = item["recipient"].as_str()?;
            if !from.starts_with('/') || !to.starts_with('/') {
                return None;
            }
            let text = item["content"]
                .as_array()?
                .iter()
                .filter(|part| matches!(part["type"].as_str(), Some("input_text" | "output_text")))
                .filter_map(|part| part["text"].as_str())
                .map(message_body)
                .collect::<Vec<_>>()
                .join("\n");
            (from.to_owned(), to.to_owned(), text)
        }
        _ => return None,
    };
    if from.is_empty() || to.is_empty() || text.trim().is_empty() {
        return None;
    }

    Some(Handoff {
        timestamp,
        from,
        to,
        text,
    })
}

fn message_body(text: &str) -> &str {
    if text.starts_with("Message Type: ") {
        if let Some((_, body)) = text.split_once("\nPayload:\n") {
            return body;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Write, path::PathBuf};

    use serde_json::json;
    use tempfile::{tempdir, TempDir};

    use super::*;

    fn header() -> Value {
        json!({"type":"session_meta","payload":{"id":"s"}})
    }

    fn log(rows: &[Value]) -> (TempDir, PathBuf) {
        let home = tempdir().unwrap();
        let dir = home.path().join("sessions/2026/01/01");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rollout-synthetic.jsonl");
        let mut file = File::create(&path).unwrap();
        for row in rows {
            writeln!(file, "{row}").unwrap();
        }
        (home, path)
    }

    fn turn_index() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE thread_turns (
                thread_id TEXT, turn_id TEXT, rollout_ordinal INTEGER,
                started_at INTEGER, rollout_byte_offset INTEGER, rollout_end_byte_offset INTEGER
            )",
        )
        .unwrap();
        db
    }

    #[test]
    fn a_different_thread_inside_the_same_profile_cannot_supply_rollout_data() {
        let (home, path) = log(&[
            json!({"type":"session_meta","payload":{"id":"s-other"}}),
            json!({"type":"turn_context","payload":{"turn_id":"same","model":"other","effort":"high","cwd":"/other"}}),
            count(53),
            reply(),
        ]);
        let db = turn_index();
        db.execute_batch(
            "INSERT INTO thread_turns VALUES ('s','same',17,12,0,NULL), ('s-other','same',23,34,0,NULL)",
        )
        .unwrap();

        let unknown = settings(&db, "s", home.path(), &path);
        assert_eq!(unknown.len(), 1);
        assert_eq!((unknown[0].ordinal, unknown[0].at), (17, 12000));
        assert!(unknown[0].model.is_none());
        assert!(unknown[0].effort.is_none());
        assert!(unknown[0].cwd.is_none());
        assert!(usage(home.path(), &path, "s").is_none());
        assert!(handoffs(home.path(), &path, "s", 10).is_empty());

        let own = settings(&db, "s-other", home.path(), &path);
        assert_eq!(own[0].model.as_deref(), Some("other"));
        assert_eq!(usage(home.path(), &path, "s-other").unwrap().used, 53);
        assert_eq!(handoffs(home.path(), &path, "s-other", 10).len(), 1);
    }

    #[test]
    fn only_a_complete_first_session_header_can_identify_the_log() {
        for invalid in [
            count(12),
            reply(),
            json!({"type":"event_msg","payload":{"id":"s"}}),
            json!({"type":"session_meta","payload":{}}),
            json!({"type":"session_meta","payload":{"id":null}}),
            json!({"type":"session_meta","payload":{"id":""}}),
            json!({"type":"session_meta","payload":{"id":"s","extra":".".repeat(MAX_EVENT_BYTES)}}),
        ] {
            let (home, path) = log(&[invalid, header(), count(100), reply()]);
            assert!(open_log(home.path(), &path, "s").is_none());
            assert!(usage(home.path(), &path, "s").is_none());
            assert!(handoffs(home.path(), &path, "s", 10).is_empty());
        }

        let (home, path) = log(&[json!({"type":"session_meta","payload":{"id":""}})]);
        assert!(open_log(home.path(), &path, "").is_none());
        fs::write(&path, header().to_string()).unwrap();
        assert!(open_log(home.path(), &path, "s").is_none());
    }

    #[test]
    fn an_open_log_stays_bound_to_the_verified_file_after_replacement() {
        let (home, path) = log(&[header(), count(15)]);
        let mut file = open_log(home.path(), &path, "s").unwrap();
        let original = fs::read(&path).unwrap();
        fs::rename(&path, path.with_extension("old")).unwrap();
        fs::write(
            &path,
            b"{\"type\":\"session_meta\",\"payload\":{\"id\":\"other\"}}\n",
        )
        .unwrap();

        let mut bytes = Vec::new();
        file.rewind().unwrap();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, original);
        assert!(open_log(home.path(), &path, "s").is_none());
    }

    #[test]
    fn model_and_effort_can_change_independently_on_consecutive_turns() {
        let (home, path) = log(&[
            header(),
            json!({"type":"turn_context","payload":{"turn_id":"t0","model":"a","effort":"low","cwd":"/one"}}),
            json!({"type":"turn_context","payload":{"turn_id":"t1","model":"a","effort":"high","cwd":"/two"}}),
            json!({"type":"turn_context","payload":{"turn_id":"t2","model":"b","effort":"high"}}),
            json!({"type":"turn_context","payload":{"turn_id":"t3","model":null,"effort":"medium","cwd":"/three"}}),
            json!({"type":"turn_context","payload":{"turn_id":"t4","model":"c","effort":42}}),
        ]);
        let db = turn_index();
        let bytes = fs::read(&path).unwrap();
        let mut lines = bytes.split_inclusive(|b| *b == b'\n');
        let mut start = lines.next().unwrap().len();
        for (i, line) in lines.enumerate() {
            let end = start + line.len();
            db.execute(
                "INSERT INTO thread_turns VALUES ('s', ?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![format!("t{i}"), i * 10, i + 1, start, end],
            )
            .unwrap();
            start = end;
        }
        db.execute_batch("PRAGMA query_only = ON").unwrap();

        let turns = settings(&db, "s", home.path(), &path);
        assert_eq!(turns.len(), 5);
        assert_eq!((turns[1].ordinal, turns[1].at), (10, 2000));
        let actual: Vec<_> = turns
            .iter()
            .map(|t| (t.model.as_deref(), t.effort.as_deref(), t.cwd.as_deref()))
            .collect();
        assert_eq!(
            actual,
            [
                (Some("a"), Some("low"), Some("/one")),
                (Some("a"), Some("high"), Some("/two")),
                (Some("b"), Some("high"), None),
                (None, Some("medium"), Some("/three")),
                (Some("c"), None, None),
            ]
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn settings_require_an_exact_turn_id_and_respect_the_indexed_range() {
        let (home, path) = log(&[
            header(),
            json!({"type":"turn_context","payload":{"turn_id":"id-extra","model":"other"}}),
            json!({"type":"event_msg","payload":{"turn_id":"id","model":"other"}}),
            json!({"type":"turn_context","payload":{"turn_id":"id","model":"selected"}}),
            json!({"type":"turn_context","payload":{"turn_id":"past-end","model":"other"}}),
            json!({"type":"turn_context","payload":{"turn_id":"no-offset","model":"other"}}),
        ]);
        let db = turn_index();
        db.execute_batch(
            "INSERT INTO thread_turns VALUES
                ('other','id-extra',1,1,0,NULL),
                ('s','past-end',2,1,0,100),
                ('s','missing',3,2,0,NULL),
                ('s','id',4,3,0,NULL),
                ('s','no-offset',5,4,NULL,NULL),
                ('s','id-extra',6,5,-1,NULL),
                ('s','id-extra',7,6,0,-1)",
        )
        .unwrap();

        let turns = settings(&db, "s", home.path(), &path);
        assert_eq!(turns.len(), 6);
        assert_eq!(turns[2].model.as_deref(), Some("selected"));
        assert_eq!(turns.iter().filter(|t| t.model.is_some()).count(), 1);
        let other = tempdir().unwrap();
        let unknown = settings(&db, "s", other.path(), &path);
        assert_eq!(unknown.len(), 6);
        assert!(unknown.iter().all(|t| t.model.is_none()));
    }

    #[test]
    fn a_turn_index_without_end_offsets_still_supports_exact_matches() {
        let (home, path) = log(&[
            header(),
            json!({"type":"turn_context","payload":{"turn_id":"other","model":"other"}}),
            json!({"type":"turn_context","payload":{"turn_id":"ours","model":"selected"}}),
        ]);
        let db = turn_index();
        db.execute_batch(
            "ALTER TABLE thread_turns DROP COLUMN rollout_end_byte_offset;
             INSERT INTO thread_turns VALUES ('s','ours',1,1,0), ('s','missing',2,2,0)",
        )
        .unwrap();

        let turns = settings(&db, "s", home.path(), &path);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].model.as_deref(), Some("selected"));
        assert!(turns[1].model.is_none());
    }

    #[test]
    fn settings_skip_incomplete_and_out_of_budget_contexts() {
        let (home, path) = log(&[
            header(),
            json!({"type":"event_msg","payload":".".repeat(TURN_BYTES as usize)}),
            json!({"type":"turn_context","payload":{"turn_id":"far","model":"ignored"}}),
        ]);
        let large_start = fs::metadata(&path).unwrap().len();
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"turn_context","payload":{"turn_id":"large","model":"ignored","extra":".".repeat(MAX_EVENT_BYTES)}})
        )
        .unwrap();
        let active_start = fs::metadata(&path).unwrap().len();
        file.write_all(
            br#"{"type":"turn_context","payload":{"turn_id":"active","model":"partial""#,
        )
        .unwrap();
        let db = turn_index();
        db.execute(
            "INSERT INTO thread_turns VALUES
                ('s','far',1,1,0,?1), ('s','large',2,2,?1,?2), ('s','active',3,3,?2,NULL)",
            [large_start, active_start],
        )
        .unwrap();

        let turns = settings(&db, "s", home.path(), &path);
        assert_eq!(turns.len(), 3);
        assert!(turns.iter().all(|t| t.model.is_none()));
    }

    #[test]
    fn settings_keep_only_the_latest_500_turns_in_rollout_order() {
        let (home, path) = log(&[header()]);
        let db = turn_index();
        db.execute_batch(
            "WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<502)
             INSERT INTO thread_turns SELECT 's', 't'||i, i, 1, NULL, NULL FROM seq",
        )
        .unwrap();

        let turns = settings(&db, "s", home.path(), &path);
        assert_eq!(turns.len(), 500);
        assert_eq!((turns[0].ordinal, turns[499].ordinal), (3, 502));
        assert!(settings(&db, "missing", home.path(), &path).is_empty());
    }

    fn count(tokens: u64) -> Value {
        json!({"type": "event_msg", "payload": {"type": "token_count", "info": {
            "last_token_usage": {"total_tokens": tokens},
            "total_token_usage": {"total_tokens": 123456},
            "model_context_window": 4096
        }}})
    }

    fn instruction(name: &str, message: &str) -> Value {
        json!({"type": "response_item", "timestamp": "2026-01-01T00:00:00Z", "payload": {
            "type": "function_call", "namespace": "collaboration", "name": name,
            "arguments": json!({"target": "helper", "task_name": "helper", "message": message}).to_string()
        }})
    }

    fn reply() -> Value {
        json!({"type": "response_item", "timestamp": "2026-01-01T00:00:01Z", "payload": {
            "type": "agent_message", "author": "/root/helper", "recipient": "/root", "content": [
                {"type": "input_text", "text": "Message Type: MESSAGE\nTask name: helper\nSender: /root/helper\nPayload:\nDone"},
                {"type": "encrypted_content", "text": "private"}
            ]
        }})
    }

    #[test]
    fn context_uses_last_complete_measurement_without_modifying_input() {
        let (home, path) = log(&[
            header(),
            count(12),
            count(500),
            json!({"type":"event_msg","payload":{"type":"token_count","info":null}}),
        ]);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        write!(
            file,
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\""
        )
        .unwrap();
        let initial = fs::read(&path).unwrap();

        let context = usage(home.path(), &path, "s").unwrap();
        assert_eq!((context.used, context.limit), (500, 4096));
        assert_eq!(fs::read(path).unwrap(), initial);
    }

    #[test]
    fn absent_or_zero_window_is_unknown() {
        let mut invalid = count(120);
        invalid["payload"]["info"]["model_context_window"] = json!(0);
        let (home, path) = log(&[header(), invalid]);
        assert!(usage(home.path(), &path, "s").is_none());
    }

    #[test]
    fn only_explicit_messages_are_returned_and_limited_in_time_order() {
        let mut unknown = instruction("spawn_agent", "unrelated");
        unknown["payload"]["namespace"] = json!("other");
        let mut internal = reply();
        internal["payload"]["author"] = json!("system");
        let (home, path) = log(&[
            header(),
            internal,
            instruction("spawn_agent", "First"),
            instruction("send_message", "Second"),
            instruction("followup_task", "<b>Third</b>"),
            reply(),
            unknown,
            json!({"type":"response_item","payload":{"type":"message","role":"system","content":"private"}}),
            json!({"type":"response_item","payload":{"type":"reasoning","text":"private"}}),
        ]);

        assert!(handoffs(home.path(), &path, "s", 0).is_empty());
        let all = handoffs(home.path(), &path, "s", 10);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].to, "/root/helper");
        assert_eq!(all[0].from, "/root");
        let recent = handoffs(home.path(), &path, "s", 2);
        assert_eq!(recent[0].text, "<b>Third</b>");
        assert_eq!(recent[1].text, "Done");
        assert_eq!(recent[1].from, "/root/helper");
        assert_eq!(recent[1].to, "/root");
    }

    #[test]
    fn fork_ordinals_filter_inherited_events_and_unknown_forks_fail_closed() {
        let mut header = json!({"type":"session_meta","payload":{
            "id":"s","agent_path":"/root/a","forked_from_id":"parent", "parent_thread_id":"parent"
        }});
        let (home, path) = log(&[header.clone(), count(400), reply()]);
        assert!(usage(home.path(), &path, "s").is_none());
        assert!(handoffs(home.path(), &path, "s", 1).is_empty());

        header["payload"]["subagent_history_start_ordinal"] = json!(3);
        let (home, path) = log(&[
            header,
            count(400),
            reply(),
            instruction("spawn_agent", "Next"),
        ]);
        assert!(usage(home.path(), &path, "s").is_none());
        let events = handoffs(home.path(), &path, "s", 10);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].from, "/root/a");
        assert_eq!(events[0].to, "/root/a/helper");
    }

    #[test]
    fn fork_without_ordinal_only_exposes_history_after_first_own_usage_record() {
        let header =
            json!({"type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}});
        let (home, path) = log(&[
            header,
            count(100),
            reply(),
            json!({"type":"token_usage_record","payload":{"thread_id":"child"}}),
            count(50),
            instruction("send_message", "Own"),
        ]);
        assert_eq!(usage(home.path(), &path, "child").unwrap().used, 50);
        let events = handoffs(home.path(), &path, "child", 10);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text, "Own");
    }

    #[test]
    fn clipped_fork_uses_own_record_as_proof_of_new_history() {
        let header = json!({"type":"session_meta","payload":{
            "id":"child","forked_from_id":"parent", "subagent_history_start_ordinal":8
        }});
        let (home, path) = log(&[
            header,
            count(1),
            count(2),
            count(3),
            json!({"type":"world_state","payload":{"extra":".".repeat(USAGE_BYTES)}}),
            json!({"type":"token_usage_record","payload":{"thread_id":"parent"}}),
            count(200),
            json!({"type":"world_state","payload":{}}),
        ]);
        assert!(usage(home.path(), &path, "child").is_none());

        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"token_usage_record","payload":{"thread_id":"child"}})
        )
        .unwrap();
        writeln!(file, "{}", count(100)).unwrap();
        assert_eq!(usage(home.path(), &path, "child").unwrap().used, 100);
    }

    #[test]
    fn bounded_tail_skips_fragment_and_oversized_events() {
        let giant = "a".repeat(HANDOFF_BYTES + 32);
        let (home, path) = log(&[
            header(),
            count(1),
            instruction("spawn_agent", "Old"),
            json!({"type":"world_state","payload":{"extra":giant}}),
            instruction("send_message", &"x".repeat(MAX_EVENT_BYTES)),
            reply(),
        ]);
        assert!(usage(home.path(), &path, "s").is_none());
        assert_eq!(handoffs(home.path(), &path, "s", 10).len(), 1);

        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{}", count(500)).unwrap();
        assert_eq!(usage(home.path(), &path, "s").unwrap().used, 500);
    }

    #[test]
    fn only_rollout_files_in_the_selected_profile_are_opened() {
        let (home, path) = log(&[header(), count(50)]);
        let other = tempdir().unwrap();
        assert!(usage(other.path(), &path, "s").is_none());

        let archive = home.path().join("archived_sessions");
        fs::create_dir(&archive).unwrap();
        fs::rename(&path, archive.join("rollout-copy.jsonl")).unwrap();
        let relative = Path::new("archived_sessions/rollout-copy.jsonl");
        assert_eq!(usage(home.path(), relative, "s").unwrap().used, 50);
        fs::rename(
            archive.join("rollout-copy.jsonl"),
            archive.join("other.jsonl"),
        )
        .unwrap();
        assert!(usage(home.path(), &archive.join("other.jsonl"), "s").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_to_another_profile_are_rejected() {
        use std::os::unix::fs::symlink;
        let (other, path) = log(&[header(), count(50), reply()]);
        let home = tempdir().unwrap();
        symlink(other.path().join("sessions"), home.path().join("sessions")).unwrap();
        let escape = path.strip_prefix(other.path()).unwrap();
        assert!(usage(home.path(), escape, "s").is_none());

        let archive = home.path().join("archived_sessions");
        fs::create_dir(&archive).unwrap();
        let link = archive.join("rollout-link.jsonl");
        symlink(path, &link).unwrap();
        assert!(handoffs(home.path(), &link, "s", 10).is_empty());
    }
}
