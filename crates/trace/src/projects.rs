//! Codex assigns threads to projects by ID. Several projects may share a folder.
use crate::catalog::{self, Thread};
use rusqlite::{Connection, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const MAX_SETTING_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub position: Option<i64>,
}

fn project(id: &str, name: &str, position: Option<i64>) -> Option<Project> {
    if id.len() > 256 || name.len() > 4096 || id.trim().is_empty() || name.trim().is_empty() {
        return None;
    }

    Some(Project {
        id: id.into(),
        name: catalog::title(name),
        position,
    })
}

// Keep optional project metadata separate from the thread query. Even a damaged
// projects table must not hide sessions or duplicate a thread with an ambiguous ID.
pub(crate) fn catalog(db: &Connection) -> Result<HashMap<String, Project>> {
    let columns = catalog::columns(db, "projects")?;
    if !columns.contains("id") || !columns.contains("name") {
        return Ok(HashMap::new());
    }

    let position = if columns.contains("position") {
        "position"
    } else {
        "NULL"
    };
    let mut query = db.prepare(&format!(
        "SELECT id, name, {position} FROM projects GROUP BY id COLLATE BINARY HAVING COUNT(*) = 1"
    ))?;
    let mut rows = query.query([])?;

    let mut projects = HashMap::new();
    while let Some(row) = rows.next()? {
        let (Ok(id), Ok(name)) = (row.get_ref(0)?.as_str(), row.get_ref(1)?.as_str()) else {
            continue;
        };

        if let Some(project) = project(id, name, row.get_ref(2)?.as_i64().ok()) {
            projects.insert(id.to_owned(), project);
        }
    }
    Ok(projects)
}

// Fetch one consistent snapshot of just the membership keys. Never serialize
// the settings objects themselves: they include unrelated paths and metadata.
fn settings(db: &Connection) -> Result<Value> {
    let mut query = db.prepare(
        "SELECT key, CASE WHEN length(CAST(value AS BLOB)) <= ?1 AND count(*) = 1 THEN value END
         FROM settings WHERE scope = 'global' AND key IN (
             'local-projects', 'thread-project-assignments', 'thread-project-membership-host-ids',
             'projectless-thread-ids', 'project-order'
         ) GROUP BY key",
    )?;
    let mut rows = query.query([MAX_SETTING_BYTES])?;

    let mut values = Value::default();
    while let Some(row) = rows.next()? {
        let key = row.get_ref(0)?.as_str()?;
        values[key] = row
            .get_ref(1)?
            .as_str()
            .ok()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
    }
    Ok(values)
}

pub(crate) fn apply_desktop(db: &Connection, threads: &mut [Thread]) -> Result<()> {
    let values = settings(db)?;
    let hosts = values.get("thread-project-membership-host-ids");
    let excluded: Option<HashSet<_>> = match values.get("projectless-thread-ids") {
        None => Some(HashSet::new()),
        Some(Value::Array(ids)) => Some(ids.iter().filter_map(Value::as_str).collect()),
        Some(_) => None,
    };
    let order: HashMap<_, _> = values["project-order"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, v)| Some((v.as_str()?, i as i64)))
        .collect();

    for thread in threads {
        let key = thread.id.as_str();
        let host = hosts.and_then(|map| map.get(key));
        if excluded.as_ref().is_some_and(|ids| ids.contains(key))
            || host.is_some_and(|v| v != "local")
        {
            thread.project = None;
            continue;
        }

        let Some(assignment) = values["thread-project-assignments"].get(key) else {
            continue;
        };

        // An explicit Desktop assignment replaces the catalog even if its
        // project was deleted or cannot be verified on this host.
        thread.project = None;
        if excluded.is_none()
            || assignment["projectKind"] != "local"
            || (hosts.is_some() && host.is_none())
        {
            continue;
        }
        let Some(id) = assignment["projectId"].as_str() else {
            continue;
        };
        let record = &values["local-projects"][id];
        if record["id"] == id {
            thread.project = record["name"]
                .as_str()
                .and_then(|name| project(id, name, order.get(id).copied()));
        }
    }
    Ok(())
}
