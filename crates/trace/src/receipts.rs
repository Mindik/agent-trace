//! Optional local launch receipts. No prompts, commands, environment or output.
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub parent_id: String,
    pub child_id: String,
    pub started_ms: i64,
}

fn id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

impl Receipt {
    fn valid(&self) -> bool {
        self.started_ms > 0 && valid_pair(&self.parent_id, &self.child_id)
    }

    fn filename(&self) -> String {
        format!("{}-{}.json", self.parent_id, self.child_id)
    }
}

fn valid_pair(parent: &str, child: &str) -> bool {
    id(parent) && id(child) && !parent.eq_ignore_ascii_case(child)
}

// A custom link directory may contain unrelated account files. Filter before opening.
fn receipt_name(name: &str) -> bool {
    let Some((parent, rest)) = name
        .strip_suffix(".json")
        .and_then(|pair| pair.split_at_checked(36))
    else {
        return false;
    };
    rest.strip_prefix('-')
        .is_some_and(|child| valid_pair(parent, child))
}

pub(crate) fn directory() -> Option<PathBuf> {
    if let Some(path) = env::var_os("AGENT_TRACE_LINK_DIR") {
        let path = PathBuf::from(path);
        return path.is_absolute().then_some(path);
    }
    #[cfg(target_os = "macos")]
    let data = env::home_dir()?.join("Library/Application Support");
    #[cfg(windows)]
    let data = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    #[cfg(not(any(windows, target_os = "macos")))]
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".local/share")))?;
    Some(data.join("dev.mindik.agenttrace/links"))
}

pub fn record(parent_id: &str, child_id: &str, started_ms: i64) -> io::Result<()> {
    let dir = directory().ok_or(io::ErrorKind::NotFound)?;
    write(
        &dir,
        Receipt {
            parent_id: parent_id.into(),
            child_id: child_id.into(),
            started_ms,
        },
    )
}

fn write(dir: &Path, receipt: Receipt) -> io::Result<()> {
    if !receipt.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let mut builder = fs::DirBuilder::new();
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        builder.mode(0o700);
        options.mode(0o600);
    }
    builder.recursive(true).create(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let filename = receipt.filename();
    let temp = dir.join(format!(".{filename}.{}.tmp", std::process::id()));
    let mut file = options.write(true).create_new(true).open(&temp)?;
    file.write_all(&serde_json::to_vec(&receipt)?)?;
    drop(file);
    fs::rename(temp, dir.join(filename))
}

#[derive(Default)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    pub rows: Vec<Receipt>,
}

impl Store {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    pub fn refresh(&mut self, force: bool) -> bool {
        let Some(dir) = &self.path else { return false };
        let latest = dir
            .symlink_metadata()
            .ok()
            .filter(|m| m.is_dir())
            .and_then(|m| m.modified().ok());
        if latest == self.modified && !force {
            return false;
        }
        self.modified = latest;
        self.rows.clear();
        if latest.is_none() {
            return true;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            self.modified = None;
            return true;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_str().is_some_and(receipt_name)
                || !entry.file_type().is_ok_and(|f| f.is_file())
            {
                continue;
            }
            let Ok(file) = fs::File::open(entry.path()) else {
                continue;
            };
            let Ok(row) = serde_json::from_reader::<_, Receipt>(file.take(1024)) else {
                continue;
            };
            if row.valid() && entry.file_name() == row.filename().as_str() {
                self.rows.push(row);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_receipt_names_are_candidates_for_opening() {
        let parent = "12345678-1234-1234-1234-123456789012";
        let child = "12345678-1234-1234-1234-123456789013";
        let name = format!("{parent}-{child}.json");
        assert!(receipt_name(&name));
        for invalid in [
            "auth.json",
            "other.json",
            &format!(".{name}.42.tmp"),
            &format!("{parent}-{parent}.json"),
            &format!("{child}_{parent}.json"),
            &format!("{}я-{child}.json", &parent[..35]),
            &format!("{child}-x.json"),
        ] {
            assert!(!receipt_name(invalid));
        }
    }

    #[test]
    fn only_a_valid_pair_can_be_written_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::new(Some(dir.path().to_owned()));
        let mut receipt = Receipt {
            parent_id: "../outside".into(),
            child_id: "12345678-1234-1234-1234-123456789012".into(),
            started_ms: 1,
        };
        assert!(write(
            dir.path(),
            Receipt {
                parent_id: receipt.parent_id.clone(),
                child_id: receipt.child_id.clone(),
                started_ms: 1
            }
        )
        .is_err());
        receipt.parent_id = "12345678-1234-1234-1234-123456789013".into();
        write(dir.path(), receipt).unwrap();
        assert!(store.refresh(false));
        assert_eq!(store.rows.len(), 1);
        assert!(!store.refresh(false));
    }
}
