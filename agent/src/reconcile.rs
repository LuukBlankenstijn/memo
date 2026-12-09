use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use serde_json::{Map, Value, json};

use crate::config::{Membership, Platform};
use crate::registry::{Peer, Registry, RegistryError};
use crate::state::{ManagedDevice, State, StateFile};
use crate::syncthing::{Syncthing, SyncthingError};

pub const FOLDER_ID: &str = "memo";
pub const IGNORE_LINE: &str = "(?d).memo-*.tmp";
const FOLDER_PATH: &str = "/rest/config/folders/memo";

#[derive(Debug)]
pub enum CycleError {
    SyncthingUnavailable(String),
    Stopped(String),
}

impl std::fmt::Display for CycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CycleError::SyncthingUnavailable(detail) => write!(f, "{detail}"),
            CycleError::Stopped(detail) => write!(f, "cycle stopped: {detail}"),
        }
    }
}

impl From<SyncthingError> for CycleError {
    fn from(error: SyncthingError) -> CycleError {
        match error {
            SyncthingError::Unavailable(_) => CycleError::SyncthingUnavailable(error.to_string()),
            SyncthingError::Rejected(..) => CycleError::Stopped(error.to_string()),
        }
    }
}

pub struct Reconciler<'a> {
    pub config: &'a Membership,
    pub registry: &'a dyn Registry,
    pub state_file: &'a StateFile,
    registry_healthy: Option<bool>,
}

struct Cycle<'a> {
    config: &'a Membership,
    state_file: &'a StateFile,
    lock: crate::state::Lock,
    state: State,
}

impl Cycle<'_> {
    fn save(&self) -> Result<(), CycleError> {
        self.state_file
            .save(&self.lock, &self.state)
            .map_err(|error| CycleError::Stopped(format!("cannot write the state file: {error}")))
    }
}

pub fn short_name(id: &str) -> &str {
    &id[..id.len().min(7)]
}

fn now() -> String {
    jiff::Timestamp::now()
        .round(jiff::Unit::Second)
        .unwrap()
        .to_string()
}

fn differs(current: &Value, desired: &Value) -> bool {
    match (current, desired) {
        (Value::Object(current), Value::Object(desired)) => desired.iter().any(|(key, value)| {
            current
                .get(key)
                .is_none_or(|current| differs(current, value))
        }),
        _ => current != desired,
    }
}

fn changed_fields(current: &Value, desired: &Map<String, Value>) -> Map<String, Value> {
    desired
        .iter()
        .filter(|(key, value)| {
            current
                .get(key.as_str())
                .is_none_or(|current| differs(current, value))
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn merge(base: &mut Value, overlay: &Value) {
    match (base, overlay) {
        (Value::Object(base), Value::Object(overlay)) => {
            for (key, value) in overlay {
                merge(base.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base, overlay) => *base = overlay.clone(),
    }
}

impl<'a> Reconciler<'a> {
    pub fn new(
        config: &'a Membership,
        registry: &'a dyn Registry,
        state_file: &'a StateFile,
    ) -> Reconciler<'a> {
        Reconciler {
            config,
            registry,
            state_file,
            registry_healthy: None,
        }
    }

    fn registry_result<T>(&mut self, result: Result<T, RegistryError>) -> Option<T> {
        match result {
            Ok(value) => {
                if self.registry_healthy == Some(false) {
                    eprintln!("registry reachable again");
                }
                self.registry_healthy = Some(true);
                Some(value)
            }
            Err(error @ RegistryError::Rejected(_)) => {
                eprintln!("error: {error}");
                None
            }
            Err(error) => {
                if self.registry_healthy != Some(false) {
                    eprintln!("warning: {error}");
                }
                self.registry_healthy = Some(false);
                None
            }
        }
    }

    pub fn run(&mut self, syncthing: Option<&Syncthing>) -> Result<(), CycleError> {
        let lock = self
            .state_file
            .lock()
            .map_err(|error| CycleError::Stopped(format!("cannot lock the state file: {error}")))?;
        let state = self.state_file.load(&lock).map_err(CycleError::Stopped)?;
        let mut cycle = Cycle {
            config: self.config,
            state_file: self.state_file,
            lock,
            state,
        };

        let live_id = syncthing.map(Syncthing::my_id).transpose();
        let (my_id, syncthing_error) = match live_id {
            Ok(Some(id)) => (Some(id), None),
            Ok(None) => (None, Some("syncthing is not configured".to_string())),
            Err(error) => (None, Some(error.to_string())),
        };
        let mut previous_id = None;
        if let Some(id) = &my_id
            && cycle.state.device_id.as_ref() != Some(id)
        {
            previous_id = cycle.state.device_id.replace(id.clone());
            cycle.save()?;
        }
        let Some(id) = my_id.or_else(|| cycle.state.device_id.clone()) else {
            return Err(CycleError::SyncthingUnavailable(
                syncthing_error.unwrap_or_default(),
            ));
        };

        let registered = self
            .registry
            .register(&id, self.config.platform, &self.config.addresses);
        let reachable = match registered {
            Err(RegistryError::Rejected(detail)) => {
                eprintln!("error: registry rejected our registration: {detail}");
                true
            }
            other => self.registry_result(other).is_some(),
        };
        if reachable
            && let Some(old) = previous_id
            && let Err(error) = self.registry.delete(&old)
        {
            eprintln!("warning: could not remove our previous ID {old} from the registry: {error}");
        }
        let listed = self.registry.list();
        let peers = self
            .registry_result(listed)
            .filter(|peers| peers.iter().any(|peer| peer.device_id == id));
        if peers.is_none() && self.registry_healthy == Some(true) {
            eprintln!(
                "warning: the registry list does not contain this device; leaving peers as they are"
            );
        }

        if let Some(error) = syncthing_error {
            return Err(CycleError::SyncthingUnavailable(error));
        }
        let syncthing = syncthing.expect("syncthing answered above");

        let password = self.password();
        let desired =
            peers.map(|peers| desired_peers(self.config, &id, peers, &password, &cycle.state));

        ensure_folder(&cycle, syncthing, &id)?;
        if self.config.platform.trusted() {
            ensure_ignore_line(syncthing)?;
        }
        if let Some(desired) = &desired {
            let key = match &password {
                Password::Present(key) => Some(key.as_str()),
                _ => None,
            };
            apply_devices(&mut cycle, syncthing, &desired.peers)?;
            apply_shares(&mut cycle, syncthing, &id, desired, key)?;
            remove_devices(&mut cycle, syncthing, desired)?;
        }
        if let Some(options) = &self.config.syncthing_options {
            apply_options(syncthing, options)?;
        }
        if desired.is_some() {
            cycle.state.last_registry_sync = Some(now());
            cycle.save()?;
        }
        Ok(())
    }

    fn password(&self) -> Password {
        let Some(file) = self.config.folder.encryption_password_file.as_ref() else {
            return Password::NotConfigured;
        };
        match fs::read_to_string(file) {
            Ok(password) if !password.trim_end_matches(['\n', '\r']).is_empty() => {
                Password::Present(password.trim_end_matches(['\n', '\r']).to_string())
            }
            Ok(_) => {
                eprintln!(
                    "error: the folder password file {} is empty",
                    file.display()
                );
                Password::Unavailable
            }
            Err(error) => {
                eprintln!(
                    "error: cannot read the folder password from {}: {error}",
                    file.display()
                );
                Password::Unavailable
            }
        }
    }
}

enum Password {
    NotConfigured,
    Unavailable,
    Present(String),
}

struct Desired {
    peers: BTreeMap<String, Peer>,
    held: BTreeSet<String>,
}

fn desired_peers(
    config: &Membership,
    my_id: &str,
    peers: Vec<Peer>,
    password: &Password,
    state: &State,
) -> Desired {
    let mut desired = Desired {
        peers: BTreeMap::new(),
        held: BTreeSet::new(),
    };
    let mut skipped_server = false;
    for peer in peers.into_iter().filter(|peer| peer.device_id != my_id) {
        let needs_password = config.platform.trusted() && peer.platform == Platform::Server;
        match password {
            Password::Present(_) => {}
            _ if !needs_password => {}
            Password::Unavailable if state.managed_devices.contains_key(&peer.device_id) => {
                desired.held.insert(peer.device_id);
                continue;
            }
            _ => {
                skipped_server = true;
                continue;
            }
        }
        desired.peers.insert(peer.device_id.clone(), peer);
    }
    if skipped_server {
        eprintln!(
            "error: no folder password is available, so server peers are not shared the folder"
        );
    }
    desired
}

fn untrusted(config: &Membership, peer: &Peer) -> bool {
    config.platform.trusted() && peer.platform == Platform::Server
}

fn folder_fields(config: &Membership) -> Map<String, Value> {
    let mut fields = Map::new();
    let trusted = config.platform.trusted();
    fields.insert(
        "type".into(),
        json!(if trusted {
            "sendreceive"
        } else {
            "receiveencrypted"
        }),
    );
    fields.insert("fsWatcherEnabled".into(), json!(true));
    if trusted {
        fields.insert("maxConflicts".into(), json!(-1));
    }
    fields.insert(
        "versioning".into(),
        config
            .folder
            .versioning
            .clone()
            .unwrap_or_else(|| json!({"type": ""})),
    );
    fields.insert("paused".into(), json!(false));
    fields
}

fn ensure_folder(cycle: &Cycle, syncthing: &Syncthing, my_id: &str) -> Result<(), CycleError> {
    let config = cycle.config;
    let path = config.folder.path.to_string_lossy().to_string();
    let desired = folder_fields(config);
    match syncthing.get_optional(FOLDER_PATH)? {
        None => {
            let mut folder = syncthing.get("/rest/config/defaults/folder")?;
            merge(&mut folder, &Value::Object(desired));
            merge(
                &mut folder,
                &json!({
                    "id": FOLDER_ID,
                    "label": FOLDER_ID,
                    "path": path,
                }),
            );
            folder["devices"] =
                json!([{"deviceID": my_id, "introducedBy": "", "encryptionPassword": ""}]);
            syncthing.post("/rest/config/folders", &folder)?;
            eprintln!("created the memo folder at {path}");
        }
        Some(folder) => {
            let current_path = folder["path"].as_str().unwrap_or_default();
            if current_path.trim_end_matches('/') != path.trim_end_matches('/') {
                return Err(CycleError::Stopped(format!(
                    "the memo folder is at {current_path}, not {path}; the agent never moves a folder"
                )));
            }
            let changes = changed_fields(&folder, &desired);
            if !changes.is_empty() {
                syncthing.patch(FOLDER_PATH, &Value::Object(changes))?;
            }
        }
    }
    Ok(())
}

fn ensure_ignore_line(syncthing: &Syncthing) -> Result<(), CycleError> {
    let path = format!("/rest/db/ignores?folder={FOLDER_ID}");
    let current = syncthing.get(&path)?;
    let mut lines: Vec<Value> = current["ignore"].as_array().cloned().unwrap_or_default();
    if lines.iter().any(|line| line == IGNORE_LINE) {
        return Ok(());
    }
    lines.push(json!(IGNORE_LINE));
    syncthing.post(&path, &json!({ "ignore": lines }))?;
    Ok(())
}

fn device_fields(config: &Membership, peer: &Peer) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("name".into(), json!(short_name(&peer.device_id)));
    fields.insert("addresses".into(), json!(peer.addresses));
    fields.insert("untrusted".into(), json!(untrusted(config, peer)));
    fields
}

fn syncthing_devices(syncthing: &Syncthing) -> Result<BTreeMap<String, Value>, CycleError> {
    Ok(syncthing
        .get("/rest/config/devices")?
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|device| Some((device["deviceID"].as_str()?.to_string(), device)))
        .collect())
}

fn apply_devices(
    cycle: &mut Cycle,
    syncthing: &Syncthing,
    desired: &BTreeMap<String, Peer>,
) -> Result<(), CycleError> {
    let existing = syncthing_devices(syncthing)?;
    for (id, peer) in desired {
        let fields = device_fields(cycle.config, peer);
        match existing.get(id) {
            None => {
                cycle.state.managed_devices.insert(
                    id.clone(),
                    ManagedDevice {
                        platform: peer.platform,
                        added_at: now(),
                    },
                );
                cycle.save()?;
                let mut device = syncthing.get("/rest/config/defaults/device")?;
                merge(&mut device, &Value::Object(fields));
                merge(
                    &mut device,
                    &json!({
                        "deviceID": id,
                        "introducer": false,
                        "autoAcceptFolders": false,
                    }),
                );
                syncthing.post("/rest/config/devices", &device)?;
                eprintln!("added device {}", short_name(id));
            }
            Some(current) => {
                let Some(managed) = cycle.state.managed_devices.get_mut(id) else {
                    continue;
                };
                let changes = changed_fields(current, &fields);
                if !changes.is_empty() {
                    syncthing.patch(
                        &format!("/rest/config/devices/{id}"),
                        &Value::Object(changes),
                    )?;
                }
                if managed.platform != peer.platform {
                    managed.platform = peer.platform;
                    cycle.save()?;
                }
            }
        }
    }
    Ok(())
}

fn apply_shares(
    cycle: &mut Cycle,
    syncthing: &Syncthing,
    my_id: &str,
    desired: &Desired,
    password: Option<&str>,
) -> Result<(), CycleError> {
    let present: BTreeSet<String> = syncthing_devices(syncthing)?.into_keys().collect();
    let folder = syncthing.get(FOLDER_PATH)?;
    let current: Vec<Value> = folder["devices"].as_array().cloned().unwrap_or_default();
    let password_for = |peer: &Peer| -> &str {
        if untrusted(cycle.config, peer) {
            password.unwrap_or_default()
        } else {
            ""
        }
    };

    let mut devices = Vec::new();
    let mut shared = BTreeSet::new();
    let mut dropped = Vec::new();
    for entry in &current {
        let id = entry["deviceID"].as_str().unwrap_or_default().to_string();
        if id != my_id && cycle.state.managed_shares.contains(&id) && !desired.held.contains(&id) {
            match desired.peers.get(&id) {
                Some(peer) => {
                    let mut entry = entry.clone();
                    entry["encryptionPassword"] = json!(password_for(peer));
                    devices.push(entry);
                }
                None => dropped.push(id.clone()),
            }
        } else {
            devices.push(entry.clone());
        }
        shared.insert(id);
    }

    let mut added = Vec::new();
    for (id, peer) in &desired.peers {
        if present.contains(id) && !shared.contains(id) {
            devices.push(json!({
                "deviceID": id,
                "introducedBy": "",
                "encryptionPassword": password_for(peer),
            }));
            added.push(id.clone());
        }
    }

    if !added.is_empty() {
        cycle.state.managed_shares.extend(added.iter().cloned());
        cycle.save()?;
    }
    if devices != current {
        syncthing.patch(FOLDER_PATH, &json!({ "devices": devices }))?;
        for id in &added {
            eprintln!("shared the memo folder with {}", short_name(id));
        }
    }
    if !dropped.is_empty() {
        for id in &dropped {
            cycle.state.managed_shares.remove(id);
            eprintln!("stopped sharing the memo folder with {}", short_name(id));
        }
        cycle.save()?;
    }
    let stale: Vec<String> = cycle
        .state
        .managed_shares
        .iter()
        .filter(|id| !shared.contains(*id) && !added.contains(*id))
        .cloned()
        .collect();
    if !stale.is_empty() {
        for id in stale {
            cycle.state.managed_shares.remove(&id);
        }
        cycle.save()?;
    }
    Ok(())
}

fn remove_devices(
    cycle: &mut Cycle,
    syncthing: &Syncthing,
    desired: &Desired,
) -> Result<(), CycleError> {
    let leaving: Vec<String> = cycle
        .state
        .managed_devices
        .keys()
        .filter(|id| !desired.peers.contains_key(*id) && !desired.held.contains(*id))
        .cloned()
        .collect();
    for id in leaving {
        syncthing.delete(&format!("/rest/config/devices/{id}"))?;
        cycle.state.managed_devices.remove(&id);
        cycle.save()?;
        eprintln!("removed device {}", short_name(&id));
    }
    Ok(())
}

fn apply_options(
    syncthing: &Syncthing,
    options: &crate::config::SyncthingOptions,
) -> Result<(), CycleError> {
    let mut desired = Map::new();
    desired.insert("urAccepted".into(), json!(-1));
    desired.insert("crashReportingEnabled".into(), json!(false));
    desired.insert("autoUpgradeIntervalH".into(), json!(0));
    match &options.discovery {
        Some(discovery) => {
            desired.insert("globalAnnounceServers".into(), json!([discovery]));
            desired.insert("globalAnnounceEnabled".into(), json!(true));
        }
        None => {
            desired.insert("globalAnnounceEnabled".into(), json!(false));
        }
    }
    match &options.relay {
        Some(relay) => {
            desired.insert(
                "listenAddresses".into(),
                json!(["tcp://0.0.0.0:22000", "quic://0.0.0.0:22000", relay]),
            );
            desired.insert("relaysEnabled".into(), json!(true));
        }
        None => {
            desired.insert("relaysEnabled".into(), json!(false));
        }
    }
    let current = syncthing.get("/rest/config/options")?;
    let changes = changed_fields(&current, &desired);
    if changes.is_empty() {
        return Ok(());
    }
    syncthing.patch("/rest/config/options", &Value::Object(changes))?;
    if syncthing.get("/rest/config/restart-required")?["requiresRestart"] == json!(true) {
        syncthing.post("/rest/system/restart", &Value::Null)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_compares_only_desired_keys() {
        let current = json!({"type": "staggered", "params": {"maxAge": "31536000", "cleanInterval": "3600"}, "fsPath": ""});
        assert!(!differs(
            &current,
            &json!({"type": "staggered", "params": {"maxAge": "31536000"}})
        ));
        assert!(differs(&current, &json!({"params": {"maxAge": "1"}})));
        assert!(differs(&json!({"type": ""}), &json!({"type": "staggered"})));
        assert!(differs(&json!(["a", "b"]), &json!(["a"])));
    }
}
