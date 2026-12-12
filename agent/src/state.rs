use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Platform;

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedDevice {
    pub platform: Platform,
    pub added_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default)]
    pub managed_devices: BTreeMap<String, ManagedDevice>,
    #[serde(default)]
    pub managed_shares: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_registry_sync: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notifications: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "CalendarState::is_empty")]
    pub calendar: CalendarState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub collections: BTreeMap<String, OwnedCollection>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, ExportedEvent>,
}

impl CalendarState {
    pub fn is_empty(&self) -> bool {
        *self == CalendarState::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnedCollection {
    pub href: String,
    pub added_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    pub hash: String,
}

impl Default for State {
    fn default() -> State {
        State {
            version: VERSION,
            device_id: None,
            managed_devices: BTreeMap::new(),
            managed_shares: BTreeSet::new(),
            last_registry_sync: None,
            notifications: BTreeMap::new(),
            calendar: CalendarState::default(),
        }
    }
}

pub struct StateFile {
    path: PathBuf,
}

pub struct Lock {
    _file: File,
}

impl StateFile {
    pub fn new(path: PathBuf) -> StateFile {
        StateFile { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(suffix);
        self.path.with_file_name(name)
    }

    fn ensure_dir(&self) -> io::Result<()> {
        match self.path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => fs::create_dir_all(dir),
            _ => Ok(()),
        }
    }

    pub fn lock(&self) -> io::Result<Lock> {
        self.ensure_dir()?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(self.sibling(".lock"))?;
        file.lock()?;
        Ok(Lock { _file: file })
    }

    pub fn load(&self, _lock: &Lock) -> Result<State, String> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(State::default()),
            Err(error) => return Err(format!("cannot read {}: {error}", self.path.display())),
        };
        let parsed: Result<State, _> = serde_json::from_str(&text);
        match parsed {
            Ok(state) if state.version > VERSION => Err(format!(
                "{} has version {}, newer than this agent understands ({VERSION})",
                self.path.display(),
                state.version
            )),
            Ok(state) => Ok(state),
            Err(error) => {
                let stamp = jiff::Timestamp::now().as_second();
                let aside = self.sibling(&format!(".corrupt-{stamp}"));
                fs::rename(&self.path, &aside).map_err(|rename| {
                    format!("cannot move aside {}: {rename}", self.path.display())
                })?;
                eprintln!(
                    "error: {} was unreadable ({error}); moved to {} and starting with empty state",
                    self.path.display(),
                    aside.display()
                );
                Ok(State::default())
            }
        }
    }

    pub fn save(&self, _lock: &Lock, state: &State) -> io::Result<()> {
        self.ensure_dir()?;
        let temp = self.sibling(&format!(".tmp-{}", std::process::id()));
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        let mut text = serde_json::to_string_pretty(state).expect("state always serializes");
        text.push('\n');
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn missing_file_is_empty_state_and_saves_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = StateFile::new(dir.path().join("memo/agent.json"));
        let lock = file.lock().unwrap();
        let mut state = file.load(&lock).unwrap();
        assert_eq!(state, State::default());

        state.device_id = Some("ID".to_string());
        state.managed_shares.insert("P".to_string());
        file.save(&lock, &state).unwrap();
        assert_eq!(file.load(&lock).unwrap(), state);
        let mode = fs::metadata(file.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn corrupt_files_are_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = StateFile::new(dir.path().join("agent.json"));
        fs::write(file.path(), "{not json").unwrap();
        let lock = file.lock().unwrap();
        assert_eq!(file.load(&lock).unwrap(), State::default());
        let names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(
            names
                .iter()
                .any(|name| name.starts_with("agent.json.corrupt-")),
            "{names:?}"
        );
        assert!(!file.path().exists());
    }

    #[test]
    fn newer_versions_stop_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let file = StateFile::new(dir.path().join("agent.json"));
        fs::write(file.path(), r#"{"version": 2}"#).unwrap();
        let lock = file.lock().unwrap();
        assert!(file.load(&lock).unwrap_err().contains("version 2"));
        assert!(file.path().exists(), "a newer file is left alone");
    }
}
