//! Only the native picker supplies directories. The renderer edits presentation by ID.
use agent_trace_core::monitor::{validate_profile, Monitor, ProfileConfig, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[cfg(test)]
mod tests;

const ICONS: &[&str] = &[
    "device-desktop",
    "terminal",
    "repo",
    "briefcase",
    "person",
    "code",
];
const COLORS: &[&str] = &[
    "blue", "purple", "pink", "red", "orange", "green", "teal", "gray",
];
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Serialize)]
pub struct Selection {
    ticket: String,
    directory: PathBuf,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    Add {
        ticket: String,
        name: String,
        icon: String,
        color: String,
    },
    Edit {
        id: String,
        name: String,
        icon: String,
        color: String,
    },
    Enable {
        id: String,
        enabled: bool,
    },
    Remove {
        id: String,
    },
}

fn validate(profiles: &[ProfileConfig]) -> Result<()> {
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    let mut names = HashSet::new();
    for p in profiles {
        if Uuid::try_parse(&p.id).is_err() || !ids.insert(&p.id) || !p.directory.is_absolute() {
            return Err("settings");
        }
        if !paths.insert(&p.directory) {
            return Err("duplicate");
        }
        if p.name.trim().is_empty()
            || p.name != p.name.trim()
            || p.name.chars().count() > 48
            || p.name.chars().any(char::is_control)
            || !ICONS.contains(&p.icon.as_str())
            || !COLORS.contains(&p.color.as_str())
        {
            return Err("invalid");
        }
        if !names.insert(p.name.to_lowercase()) {
            return Err("duplicate_name");
        }
    }
    Ok(())
}

fn read(file: &Path) -> Result<Vec<ProfileConfig>> {
    match file.symlink_metadata() {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(meta) if meta.is_file() => {}
        _ => return Err("settings"),
    }
    let bytes = fs::read(file).map_err(|_| "settings")?;
    let profiles: Vec<ProfileConfig> = serde_json::from_slice(&bytes).map_err(|_| "settings")?;
    validate(&profiles).map_err(|_| "settings")?;
    Ok(profiles)
}

fn save(file: &Path, profiles: &[ProfileConfig]) -> std::io::Result<()> {
    let directory = file.parent().expect("profiles file has a parent");
    let mut tmp = NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut tmp, profiles)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}

pub struct Registry {
    file: PathBuf,
    profiles: Vec<ProfileConfig>,
    pending: Option<Selection>,
    local_receipts: bool,
    monitor: Monitor,
}

fn monitor(profiles: &[ProfileConfig], local_receipts: bool) -> Monitor {
    let result = Monitor::new(profiles.to_owned());
    if local_receipts {
        result.with_local_receipts()
    } else {
        result
    }
}

impl Registry {
    pub fn open(directory: &Path, local_receipts: bool) -> Result<Self> {
        let file = directory.join("profiles.json");
        let profiles = read(&file)?;
        let monitor = monitor(&profiles, local_receipts);
        Ok(Self {
            file,
            profiles,
            monitor,
            pending: None,
            local_receipts,
        })
    }

    pub fn select(&mut self, chosen: PathBuf) -> Result<Selection> {
        let directory = chosen.canonicalize().map_err(|_| "unavailable")?;
        if directory.to_str().is_none() {
            return Err("unavailable");
        }
        if self.profiles.iter().any(|p| p.directory == directory) {
            return Err("duplicate");
        }
        validate_profile(&directory)?;

        let selection = Selection {
            ticket: Uuid::new_v4().to_string(),
            directory,
        };
        self.pending = Some(selection.clone());
        Ok(selection)
    }

    pub fn discard(&mut self) {
        self.pending = None;
    }

    pub fn snapshot(&mut self, force: bool, previous: Option<u64>) -> Result<Option<Snapshot>> {
        let saved = read(&self.file)?;
        let changed = saved != self.profiles;
        if changed {
            self.profiles = saved;
            self.monitor = monitor(&self.profiles, self.local_receipts);
        }
        let result = self.monitor.refresh(force);
        Ok((changed || previous != Some(result.revision)).then(|| result.clone()))
    }

    // A second app instance may have disconnected a source since the last poll.
    pub fn current(&mut self) -> Result<&mut Monitor> {
        if read(&self.file)? != self.profiles {
            return Err("changed");
        }
        Ok(&mut self.monitor)
    }

    fn persist(&mut self, next: &[ProfileConfig]) -> Result<()> {
        // Lock a stable sibling because the settings file is replaced atomically.
        // The lock is released before importing any history.
        let directory = self.file.parent().ok_or("settings")?;
        fs::create_dir_all(directory).map_err(|_| "settings")?;
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(directory.join("profiles.lock"))
            .map_err(|_| "settings")?;
        lock.try_lock().map_err(|_| "changed")?;
        self.current()?;
        save(&self.file, next).map_err(|_| "settings")
    }

    pub fn update(&mut self, change: Change) -> Result<Snapshot> {
        let mut next = self.profiles.clone();
        let find = |id: &str| {
            self.profiles
                .iter()
                .position(|p| p.id == id)
                .ok_or("invalid")
        };
        match change {
            Change::Add {
                ticket,
                name,
                icon,
                color,
            } => {
                let pending = self
                    .pending
                    .as_ref()
                    .filter(|s| s.ticket == ticket)
                    .ok_or("invalid")?;
                validate_profile(&pending.directory)?;
                next.push(ProfileConfig {
                    id: Uuid::new_v4().to_string(),
                    directory: pending.directory.clone(),
                    name: name.trim().to_owned(),
                    icon,
                    color,
                    enabled: true,
                });
            }
            Change::Edit {
                id,
                name,
                icon,
                color,
            } => {
                let entry = &mut next[find(&id)?];
                entry.name = name.trim().to_owned();
                entry.icon = icon;
                entry.color = color;
            }
            Change::Enable { id, enabled } => next[find(&id)?].enabled = enabled,
            Change::Remove { id } => {
                next.remove(find(&id)?);
            }
        }
        validate(&next)?;

        // Leave the live monitor and selection untouched if persistence fails.
        self.persist(&next)?;
        self.profiles = next;
        self.pending = None;
        self.monitor = monitor(&self.profiles, self.local_receipts);
        Ok(self.monitor.refresh(false).clone())
    }
}
