use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use memo_agent::reminders;
use memo_agent::state::StateFile;
use memo_core::{Request, Response, Store, SystemEnvironment};
use zbus::blocking::connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

#[derive(Clone, Debug, PartialEq)]
struct Shown {
    id: u32,
    summary: String,
    actions: Vec<String>,
}

#[derive(Default)]
struct Log {
    shown: Vec<Shown>,
    closed: Vec<u32>,
}

struct FakeNotifications {
    log: Arc<Mutex<Log>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl FakeNotifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        summary: String,
        _body: String,
        actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> u32 {
        let mut log = self.log.lock().unwrap();
        let id = log.shown.len() as u32 + 1;
        log.shown.push(Shown {
            id,
            summary,
            actions,
        });
        id
    }

    fn close_notification(&self, id: u32) {
        self.log.lock().unwrap().closed.push(id);
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

struct Bus {
    daemon: Child,
    address: String,
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn private_bus(dir: &std::path::Path) -> Bus {
    let config = dir.join("bus.conf");
    std::fs::write(
        &config,
        format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>\n",
            dir.join("bus").display()
        ),
    )
    .unwrap();
    let mut daemon = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon must be on PATH (nix develop provides it)");
    let mut address = String::new();
    BufReader::new(daemon.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    Bus {
        daemon,
        address: address.trim().to_string(),
    }
}

fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn open_todo(store: &Store, workspace: &str) -> Vec<String> {
    match store
        .handle(Request::Todos {
            workspace: workspace.to_string(),
        })
        .unwrap()
    {
        Response::Todos(list) => list.open.into_iter().map(|row| row.text).collect(),
        _ => unreachable!(),
    }
}

#[test]
fn reminders_are_shown_withdrawn_and_acted_on() {
    let dir = tempfile::tempdir().unwrap();
    let bus = private_bus(dir.path());
    let log = Arc::new(Mutex::new(Log::default()));
    let server = connection::Builder::address(bus.address.as_str())
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at(
            "/org/freedesktop/Notifications",
            FakeNotifications { log: log.clone() },
        )
        .unwrap()
        .build()
        .unwrap();

    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let store = Store::open(&data, Box::new(SystemEnvironment)).unwrap();
    store
        .handle(Request::CreateWorkspace {
            name: "work".to_string(),
        })
        .unwrap();
    for text in ["Pay rent", "Call the plumber"] {
        store
            .handle(Request::AddTodo {
                workspace: "work".to_string(),
                text: text.to_string(),
                details: String::new(),
                due: Some("2020-01-01".to_string()),
                priority: Default::default(),
            })
            .unwrap();
    }

    let state_path = dir.path().join("agent.json");
    let address = bus.address.clone();
    reminders::spawn(
        data.clone(),
        StateFile::new(state_path.clone()),
        move || connection::Builder::address(address.as_str())?.build(),
    );

    wait_for("two notifications", || log.lock().unwrap().shown.len() == 2);
    let shown = log.lock().unwrap().shown.clone();
    let mut summaries: Vec<&str> = shown.iter().map(|shown| shown.summary.as_str()).collect();
    summaries.sort();
    assert_eq!(summaries, ["Call the plumber", "Pay rent"]);
    assert_eq!(&shown[0].actions[..2], ["complete", "Done"]);
    assert!(
        shown[0]
            .actions
            .iter()
            .any(|action| action.starts_with("snooze:"))
    );
    wait_for("the state file", || {
        std::fs::read_to_string(&state_path).is_ok_and(|text| text.contains("notifications"))
    });

    let plumber = shown
        .iter()
        .find(|shown| shown.summary == "Call the plumber")
        .unwrap();
    let plumber_id = match store
        .handle(Request::Todos {
            workspace: "work".to_string(),
        })
        .unwrap()
    {
        Response::Todos(list) => {
            list.open
                .into_iter()
                .find(|row| row.text == "Call the plumber")
                .unwrap()
                .id
        }
        _ => unreachable!(),
    };
    store
        .handle(Request::Complete {
            workspace: "work".to_string(),
            id: plumber_id,
        })
        .unwrap();
    wait_for("the completed todo's notification to close", || {
        log.lock().unwrap().closed.contains(&plumber.id)
    });

    let rent = shown
        .iter()
        .find(|shown| shown.summary == "Pay rent")
        .unwrap();
    let emitter = server
        .object_server()
        .interface::<_, FakeNotifications>("/org/freedesktop/Notifications")
        .unwrap();
    zbus::block_on(FakeNotifications::action_invoked(
        emitter.signal_emitter(),
        rent.id,
        "complete",
    ))
    .unwrap();
    wait_for("the Done action to complete the todo", || {
        open_todo(&store, "work").is_empty()
    });
    wait_for("its notification to close", || {
        log.lock().unwrap().closed.contains(&rent.id)
    });

    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(log.lock().unwrap().shown.len(), 2, "nothing is shown twice");
}
