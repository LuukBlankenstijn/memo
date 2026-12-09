use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use memo_core::views::Reminder;
use memo_core::{Request, Response, Store, SystemEnvironment};
use zbus::blocking::Connection;
use zbus::zvariant::Value;

use crate::state::StateFile;

const REFRESH: Duration = Duration::from_secs(60);
const DEBOUNCE: Duration = Duration::from_secs(1);
const COMPLETE: &str = "complete";
const SNOOZE_PREFIX: &str = "snooze:";

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Login {
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

enum Event {
    Changed,
    Action(u32, String),
}

pub fn spawn(
    folder: PathBuf,
    state_file: StateFile,
    connect: impl Fn() -> zbus::Result<Connection> + Send + 'static,
) {
    thread::spawn(move || {
        loop {
            if let Err(error) = run(&folder, &state_file, &connect) {
                eprintln!("warning: reminders stopped: {error}; retrying in a minute");
            }
            thread::sleep(REFRESH);
        }
    });
}

fn run(
    folder: &PathBuf,
    state_file: &StateFile,
    connect: &impl Fn() -> zbus::Result<Connection>,
) -> Result<(), String> {
    let store =
        Store::open(folder, Box::new(SystemEnvironment)).map_err(|error| error.to_string())?;
    let session = connect().map_err(|error| format!("no session bus: {error}"))?;
    let notifications =
        NotificationsProxyBlocking::new(&session).map_err(|error| error.to_string())?;
    let (sender, events) = mpsc::channel();

    let watch_sender = sender.clone();
    let _watch = store
        .watch(move |_| {
            let _ = watch_sender.send(Event::Changed);
        })
        .map_err(|error| error.to_string())?;
    listen_for_actions(&notifications, sender.clone())?;
    listen_for_resume(sender);

    let mut reminders = Reminders {
        store: &store,
        notifications: &notifications,
        state_file,
    };
    reminders.sync()?;
    loop {
        match events.recv_timeout(REFRESH) {
            Ok(Event::Action(id, action)) => reminders.act(id, &action)?,
            Ok(Event::Changed) => {
                drain(&events, &mut reminders)?;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("event sources stopped".to_string()),
        }
        reminders.sync()?;
    }
}

fn drain(events: &Receiver<Event>, reminders: &mut Reminders) -> Result<(), String> {
    loop {
        match events.recv_timeout(DEBOUNCE) {
            Ok(Event::Changed) => {}
            Ok(Event::Action(id, action)) => reminders.act(id, &action)?,
            Err(_) => return Ok(()),
        }
    }
}

fn listen_for_actions(
    notifications: &NotificationsProxyBlocking<'static>,
    sender: Sender<Event>,
) -> Result<(), String> {
    let signals = notifications
        .receive_action_invoked()
        .map_err(|error| error.to_string())?;
    thread::spawn(move || {
        for signal in signals {
            if let Ok(args) = signal.args()
                && sender
                    .send(Event::Action(args.id, args.action_key))
                    .is_err()
            {
                return;
            }
        }
    });
    Ok(())
}

fn listen_for_resume(sender: Sender<Event>) {
    thread::spawn(move || {
        let Ok(system) = Connection::system() else {
            return;
        };
        let Ok(login) = LoginProxyBlocking::new(&system) else {
            return;
        };
        let Ok(signals) = login.receive_prepare_for_sleep() else {
            return;
        };
        for signal in signals {
            if signal.args().is_ok_and(|args| !args.start) && sender.send(Event::Changed).is_err() {
                return;
            }
        }
    });
}

struct Reminders<'a> {
    store: &'a Store,
    notifications: &'a NotificationsProxyBlocking<'static>,
    state_file: &'a StateFile,
}

impl Reminders<'_> {
    fn active(&self) -> Result<Vec<Reminder>, String> {
        match self.store.handle(Request::Reminders) {
            Ok(Response::Reminders(reminders)) => Ok(reminders.active),
            Ok(_) => Err("unexpected reply to reminders".to_string()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn sync(&mut self) -> Result<(), String> {
        let active = self.active()?;
        let lock = self.state_file.lock().map_err(|error| error.to_string())?;
        let mut state = self.state_file.load(&lock)?;
        let before = state.notifications.clone();

        state.notifications.retain(|key, id| {
            let keep = active.iter().any(|reminder| &reminder.key == key);
            if !keep {
                let _ = self.notifications.close_notification(*id);
            }
            keep
        });
        for reminder in &active {
            if state.notifications.contains_key(&reminder.key) {
                continue;
            }
            match self.show(reminder) {
                Ok(id) => {
                    state.notifications.insert(reminder.key.clone(), id);
                }
                Err(error) => eprintln!("warning: cannot show a reminder: {error}"),
            }
        }

        if state.notifications != before {
            self.state_file
                .save(&lock, &state)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn show(&self, reminder: &Reminder) -> zbus::Result<u32> {
        let snoozes: Vec<(String, &str)> = reminder
            .snooze_options
            .iter()
            .map(|option| {
                (
                    format!("{SNOOZE_PREFIX}{}", option.until),
                    option.label.as_str(),
                )
            })
            .collect();
        let mut actions = vec![COMPLETE, "Done"];
        for (key, label) in &snoozes {
            actions.push(key);
            actions.push(label);
        }
        let body = format!("{} · {}", reminder.due.label, reminder.workspace);
        let hints = HashMap::from([
            ("urgency", Value::U8(1)),
            ("category", Value::from("reminder")),
        ]);
        self.notifications.notify(
            "memo",
            0,
            "checklist",
            &reminder.text,
            &body,
            &actions,
            hints,
            0,
        )
    }

    fn act(&mut self, notification: u32, action: &str) -> Result<(), String> {
        let key = {
            let lock = self.state_file.lock().map_err(|error| error.to_string())?;
            let state = self.state_file.load(&lock)?;
            state
                .notifications
                .iter()
                .find(|(_, id)| **id == notification)
                .map(|(key, _)| key.clone())
        };
        let Some(key) = key else { return Ok(()) };
        let Some(reminder) = self
            .active()?
            .into_iter()
            .find(|reminder| reminder.key == key)
        else {
            return Ok(());
        };
        let request = if action == COMPLETE {
            Request::Complete {
                workspace: reminder.workspace,
                id: reminder.id,
            }
        } else if let Some(until) = action.strip_prefix(SNOOZE_PREFIX) {
            Request::Snooze {
                workspace: reminder.workspace,
                id: reminder.id,
                until: until.to_string(),
            }
        } else {
            return Ok(());
        };
        if let Err(error) = self.store.handle(request) {
            eprintln!("warning: reminder action failed: {error}");
        }
        Ok(())
    }
}
