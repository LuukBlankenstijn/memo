use std::cell::RefCell;
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use memo_agent::config::{Config, Paths, Platform};
use memo_agent::reconcile::{CycleError, IGNORE_LINE, Reconciler};
use memo_agent::registry::{Peer, Registry, RegistryError};
use memo_agent::state::{State, StateFile};
use memo_agent::syncthing::Syncthing;
use serde_json::{Value, json};
use tempfile::TempDir;

const API_KEY: &str = "memo-agent-test-key";
const LINUX_PEER: &str = "62GY7IB-6KZM3EF-QSW27AR-TIHUYMC-QIA666O-ZX6QW7X-GNYHWYT-C5CTMAQ";
const SERVER_PEER: &str = "I4C5FXY-2YVTGVK-ABGQMUK-Z5YSIAV-MNDQZOP-DKINXNJ-PTEWOCN-VLNHJAR";
const HAND_ADDED: &str = "SKXHS6O-MN2GDNF-QC752PC-CONYH7H-B6S44OY-WH73OIV-CPP6JJT-DKLXGQN";

struct Instance {
    child: Child,
    url: String,
    dir: TempDir,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn start() -> Instance {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("syncthing");
    let status = Command::new("syncthing")
        .args(["generate", "--no-port-probing", "--home"])
        .arg(&home)
        .env("HOME", dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("syncthing must be on PATH (nix develop provides it)");
    assert!(status.success());
    let config_path = home.join("config.xml");
    let config = fs::read_to_string(&config_path)
        .unwrap()
        .replace(
            "<globalAnnounceEnabled>true</globalAnnounceEnabled>",
            "<globalAnnounceEnabled>false</globalAnnounceEnabled>",
        )
        .replace(
            "<localAnnounceEnabled>true</localAnnounceEnabled>",
            "<localAnnounceEnabled>false</localAnnounceEnabled>",
        )
        .replace(
            "<relaysEnabled>true</relaysEnabled>",
            "<relaysEnabled>false</relaysEnabled>",
        )
        .replace(
            "<natEnabled>true</natEnabled>",
            "<natEnabled>false</natEnabled>",
        )
        .replace(
            "<listenAddress>default</listenAddress>",
            "<listenAddress>tcp://127.0.0.1:0</listenAddress>",
        );
    fs::write(&config_path, config).unwrap();

    for _ in 0..5 {
        let port = free_port();
        let url = format!("http://127.0.0.1:{port}");
        let log = fs::File::create(dir.path().join("serve.log")).unwrap();
        let mut child = Command::new("syncthing")
            .args([
                "serve",
                "--no-browser",
                "--no-restart",
                "--no-port-probing",
                "--home",
            ])
            .arg(&home)
            .arg(format!("--gui-address={url}"))
            .arg(format!("--gui-apikey={API_KEY}"))
            .env("HOME", dir.path())
            .env("STNODEFAULTFOLDER", "1")
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if probe(&url, dir.path()) {
                let instance = Instance { child, url, dir };
                instance.assert_private();
                return instance;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    panic!(
        "syncthing did not start:\n{}",
        fs::read_to_string(dir.path().join("serve.log")).unwrap_or_default()
    );
}

fn probe(url: &str, dir: &std::path::Path) -> bool {
    let file = dir.join("apikey-probe");
    fs::write(&file, API_KEY).unwrap();
    Syncthing::new(&memo_agent::config::SyncthingConfig {
        url: url.to_string(),
        api_key: memo_agent::config::ApiKeySource::File(file),
    })
    .unwrap()
    .my_id()
    .is_ok()
}

impl Instance {
    fn assert_private(&self) {
        let options = self.syncthing().get("/rest/config/options").unwrap();
        assert_eq!(options["globalAnnounceEnabled"], false, "{options}");
        assert_eq!(options["localAnnounceEnabled"], false, "{options}");
        assert_eq!(options["relaysEnabled"], false, "{options}");
        assert_eq!(options["natEnabled"], false, "{options}");
        let listen = options["listenAddresses"].as_array().unwrap();
        assert!(
            listen.iter().all(|address| address
                .as_str()
                .is_some_and(|address| address.starts_with("tcp://127.0.0.1:"))),
            "{options}"
        );
    }

    fn key_file(&self) -> PathBuf {
        let path = self.dir.path().join("apikey");
        fs::write(&path, API_KEY).unwrap();
        path
    }

    fn config(&self, platform: Platform, extra: &str) -> Config {
        let platform = match platform {
            Platform::Linux => "linux",
            Platform::Android => "android",
            Platform::Server => "server",
        };
        let text = format!(
            "platform = \"{platform}\"\nstate_file = \"{state}\"\n{extra}\n\
             [registry]\nurl = \"https://registry.invalid\"\ncert_file = \"/nonexistent\"\nkey_file = \"/nonexistent\"\n\
             [syncthing]\nurl = \"{url}\"\napi_key_file = \"{key}\"\n",
            state = self.dir.path().join("agent.json").display(),
            url = self.url,
            key = self.key_file().display(),
        );
        let text = if text.contains("[folder]") {
            text
        } else {
            format!("{text}[folder]\npath = \"{}\"\n", self.data().display())
        };
        Config::parse(&text, &Paths::from_env()).unwrap()
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn syncthing(&self) -> Syncthing {
        let file = self.dir.path().join("apikey-probe");
        fs::write(&file, API_KEY).unwrap();
        Syncthing::new(&memo_agent::config::SyncthingConfig {
            url: self.url.clone(),
            api_key: memo_agent::config::ApiKeySource::File(file),
        })
        .unwrap()
    }

    fn folder(&self) -> Value {
        self.syncthing().get("/rest/config/folders/memo").unwrap()
    }

    fn device(&self, id: &str) -> Option<Value> {
        self.syncthing()
            .get("/rest/config/devices")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|device| device["deviceID"] == id)
            .cloned()
    }

    fn share(&self, id: &str) -> Option<Value> {
        self.folder()["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["deviceID"] == id)
            .cloned()
    }

    fn state(&self) -> State {
        let file = StateFile::new(self.dir.path().join("agent.json"));
        let lock = file.lock().unwrap();
        file.load(&lock).unwrap()
    }

    fn add_by_hand(&self, id: &str) {
        let syncthing = self.syncthing();
        let mut device = syncthing.get("/rest/config/defaults/device").unwrap();
        device["deviceID"] = json!(id);
        device["name"] = json!("my own device");
        syncthing.post("/rest/config/devices", &device).unwrap();
    }
}

#[derive(Default)]
struct FakeRegistry {
    peers: RefCell<Vec<Peer>>,
    hide_self: RefCell<bool>,
    registered: RefCell<Vec<String>>,
}

impl FakeRegistry {
    fn with(peers: &[(&str, Platform)]) -> FakeRegistry {
        let registry = FakeRegistry::default();
        registry.set(peers);
        registry
    }

    fn set(&self, peers: &[(&str, Platform)]) {
        *self.peers.borrow_mut() = peers
            .iter()
            .map(|(id, platform)| Peer {
                device_id: id.to_string(),
                platform: *platform,
                addresses: vec!["dynamic".to_string()],
            })
            .collect();
    }
}

impl Registry for FakeRegistry {
    fn register(
        &self,
        id: &str,
        platform: Platform,
        addresses: &[String],
    ) -> Result<(), RegistryError> {
        self.registered.borrow_mut().push(id.to_string());
        let mut peers = self.peers.borrow_mut();
        peers.retain(|peer| peer.device_id != id);
        peers.push(Peer {
            device_id: id.to_string(),
            platform,
            addresses: addresses.to_vec(),
        });
        Ok(())
    }

    fn list(&self) -> Result<Vec<Peer>, RegistryError> {
        let peers = self.peers.borrow().clone();
        let me = self.registered.borrow().last().cloned();
        Ok(peers
            .into_iter()
            .filter(|peer| !(*self.hide_self.borrow() && Some(&peer.device_id) == me.as_ref()))
            .collect())
    }

    fn delete(&self, id: &str) -> Result<(), RegistryError> {
        self.peers.borrow_mut().retain(|peer| peer.device_id != id);
        Ok(())
    }
}

fn cycle(instance: &Instance, config: &Config, registry: &FakeRegistry) -> Result<(), CycleError> {
    let state_file = StateFile::new(config.state_file.clone());
    let syncthing = instance.syncthing();
    Reconciler::new(&config.membership, registry, &state_file).run(Some(&syncthing))
}

fn password_config(instance: &Instance) -> String {
    let file = instance.dir.path().join("password");
    fs::write(&file, "hunter2\n").unwrap();
    format!(
        "[folder]\npath = \"{}\"\nencryption_password_file = \"{}\"\n",
        instance.data().display(),
        file.display()
    )
}

#[test]
fn a_trusted_agent_creates_the_folder_and_shares_it() {
    let instance = start();
    let config = instance.config(Platform::Linux, &password_config(&instance));
    let registry = FakeRegistry::with(&[
        (LINUX_PEER, Platform::Linux),
        (SERVER_PEER, Platform::Server),
    ]);
    cycle(&instance, &config, &registry).unwrap();

    let folder = instance.folder();
    assert_eq!(folder["path"], json!(instance.data().to_string_lossy()));
    assert_eq!(folder["label"], "memo");
    assert_eq!(folder["type"], "sendreceive");
    assert_eq!(folder["maxConflicts"], -1);
    assert_eq!(folder["versioning"]["type"], "");
    let ignores = instance
        .syncthing()
        .get("/rest/db/ignores?folder=memo")
        .unwrap();
    assert_eq!(ignores["ignore"], json!([IGNORE_LINE]));

    let linux = instance.device(LINUX_PEER).unwrap();
    assert_eq!(
        (linux["name"].as_str(), linux["untrusted"].as_bool()),
        (Some("62GY7IB"), Some(false))
    );
    assert_eq!(linux["introducer"], false);
    assert_eq!(linux["autoAcceptFolders"], false);
    let server = instance.device(SERVER_PEER).unwrap();
    assert_eq!(server["untrusted"], true);

    assert_eq!(
        instance.share(LINUX_PEER).unwrap()["encryptionPassword"],
        ""
    );
    assert_eq!(
        instance.share(SERVER_PEER).unwrap()["encryptionPassword"],
        "hunter2"
    );

    let state = instance.state();
    let my_id = instance.syncthing().my_id().unwrap();
    assert_eq!(state.device_id.as_deref(), Some(my_id.as_str()));
    assert_eq!(
        state.managed_devices.keys().collect::<Vec<_>>(),
        [LINUX_PEER, SERVER_PEER]
    );
    assert_eq!(
        state.managed_shares.iter().collect::<Vec<_>>(),
        [LINUX_PEER, SERVER_PEER]
    );
    assert!(state.last_registry_sync.is_some());
    assert!(
        !fs::read_to_string(&config.state_file)
            .unwrap()
            .contains("hunter2")
    );

    cycle(&instance, &config, &registry).unwrap();
    assert_eq!(instance.state().managed_devices, state.managed_devices);
    assert_eq!(instance.folder()["devices"].as_array().unwrap().len(), 3);
}

#[test]
fn hand_added_devices_and_shares_are_never_changed() {
    let instance = start();
    let config = instance.config(Platform::Linux, "");
    let registry = FakeRegistry::with(&[(LINUX_PEER, Platform::Linux)]);
    cycle(&instance, &config, &registry).unwrap();

    instance.add_by_hand(HAND_ADDED);
    let mut folder = instance.folder();
    folder["devices"]
        .as_array_mut()
        .unwrap()
        .push(json!({"deviceID": HAND_ADDED, "introducedBy": "", "encryptionPassword": ""}));
    instance
        .syncthing()
        .patch(
            "/rest/config/folders/memo",
            &json!({"devices": folder["devices"]}),
        )
        .unwrap();
    let ignores = json!({"ignore": ["// mine", "*.bak", IGNORE_LINE]});
    instance
        .syncthing()
        .post("/rest/db/ignores?folder=memo", &ignores)
        .unwrap();

    registry.set(&[(HAND_ADDED, Platform::Linux)]);
    cycle(&instance, &config, &registry).unwrap();

    assert!(
        instance.device(LINUX_PEER).is_none(),
        "a managed device that left is removed"
    );
    assert!(instance.share(LINUX_PEER).is_none());
    let hand = instance.device(HAND_ADDED).unwrap();
    assert_eq!(
        hand["name"], "my own device",
        "an unmanaged device entry is not edited"
    );
    assert!(instance.share(HAND_ADDED).is_some());
    assert!(instance.state().managed_devices.is_empty());
    assert!(
        instance.state().managed_shares.is_empty(),
        "a pre-existing share stays unmanaged"
    );
    let ignores = instance
        .syncthing()
        .get("/rest/db/ignores?folder=memo")
        .unwrap();
    assert_eq!(ignores["ignore"], json!(["// mine", "*.bak", IGNORE_LINE]));

    registry.set(&[]);
    cycle(&instance, &config, &registry).unwrap();
    assert!(instance.device(HAND_ADDED).is_some());
    assert!(instance.share(HAND_ADDED).is_some());
}

#[test]
fn without_a_password_server_peers_are_left_out_or_removed() {
    let instance = start();
    let with_password = instance.config(Platform::Linux, &password_config(&instance));
    let registry = FakeRegistry::with(&[
        (LINUX_PEER, Platform::Linux),
        (SERVER_PEER, Platform::Server),
    ]);
    cycle(&instance, &with_password, &registry).unwrap();
    assert!(instance.share(SERVER_PEER).is_some());

    fs::remove_file(instance.dir.path().join("password")).unwrap();
    cycle(&instance, &with_password, &registry).unwrap();
    let held = instance
        .share(SERVER_PEER)
        .expect("an unreadable password holds the server peer");
    assert_eq!(
        held["encryptionPassword"], "hunter2",
        "its share is left untouched"
    );
    assert!(instance.device(SERVER_PEER).is_some());

    let without_password = instance.config(Platform::Linux, "");
    cycle(&instance, &without_password, &registry).unwrap();
    assert!(instance.share(SERVER_PEER).is_none());
    assert!(instance.device(SERVER_PEER).is_none());
    assert!(instance.share(LINUX_PEER).is_some());

    let fresh = start();
    let unreadable = fresh.config(Platform::Linux, &password_config(&fresh));
    fs::remove_file(fresh.dir.path().join("password")).unwrap();
    cycle(&fresh, &unreadable, &registry).unwrap();
    assert!(
        fresh.device(SERVER_PEER).is_none(),
        "an unreadable password never adds a server peer"
    );
    assert!(fresh.share(LINUX_PEER).is_some());
}

#[test]
fn a_list_without_ourselves_changes_nothing() {
    let instance = start();
    let config = instance.config(Platform::Linux, "");
    let registry = FakeRegistry::with(&[(LINUX_PEER, Platform::Linux)]);
    cycle(&instance, &config, &registry).unwrap();

    registry.set(&[]);
    *registry.hide_self.borrow_mut() = true;
    cycle(&instance, &config, &registry).unwrap();
    assert!(instance.device(LINUX_PEER).is_some());
    assert!(instance.share(LINUX_PEER).is_some());
}

#[test]
fn a_server_agent_keeps_an_encrypted_versioned_folder() {
    let instance = start();
    let extra = format!(
        "[syncthing_options]\n[folder]\npath = \"{}\"\n",
        instance.data().display()
    );
    let config = instance.config(Platform::Server, &extra);
    let registry = FakeRegistry::with(&[
        (LINUX_PEER, Platform::Linux),
        (SERVER_PEER, Platform::Server),
    ]);
    cycle(&instance, &config, &registry).unwrap();

    let folder = instance.folder();
    assert_eq!(folder["type"], "receiveencrypted");
    assert_eq!(folder["versioning"]["type"], "staggered");
    assert_eq!(folder["versioning"]["params"]["maxAge"], "31536000");
    for peer in [LINUX_PEER, SERVER_PEER] {
        assert_eq!(instance.device(peer).unwrap()["untrusted"], false);
        assert_eq!(instance.share(peer).unwrap()["encryptionPassword"], "");
    }
    let options = instance.syncthing().get("/rest/config/options").unwrap();
    assert_eq!(options["urAccepted"], -1);
    assert_eq!(options["crashReportingEnabled"], false);
    assert_eq!(options["autoUpgradeIntervalH"], 0);
}

#[test]
fn the_agent_never_moves_a_folder() {
    let instance = start();
    let config = instance.config(Platform::Linux, "");
    let registry = FakeRegistry::with(&[]);
    cycle(&instance, &config, &registry).unwrap();

    let elsewhere = format!(
        "[folder]\npath = \"{}\"\n",
        instance.dir.path().join("other").display()
    );
    let moved = instance.config(Platform::Linux, &elsewhere);
    let error = cycle(&instance, &moved, &registry).unwrap_err();
    assert!(
        matches!(&error, CycleError::Stopped(detail) if detail.contains("never moves")),
        "{error}"
    );
    assert_eq!(
        instance.folder()["path"],
        json!(instance.data().to_string_lossy())
    );
}

#[test]
fn registration_continues_while_syncthing_is_down() {
    let instance = start();
    let config = instance.config(Platform::Linux, "");
    let registry = FakeRegistry::with(&[]);
    cycle(&instance, &config, &registry).unwrap();
    let my_id = instance.syncthing().my_id().unwrap();

    let state_file = StateFile::new(config.state_file.clone());
    let error = Reconciler::new(&config.membership, &registry, &state_file)
        .run(None)
        .unwrap_err();
    assert!(matches!(error, CycleError::SyncthingUnavailable(_)));
    assert_eq!(
        registry.registered.borrow().as_slice(),
        [my_id.clone(), my_id]
    );
}
