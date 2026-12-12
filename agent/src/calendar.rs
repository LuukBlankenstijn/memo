use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use memo_core::{Request, Response, Store, SystemEnvironment};
use reqwest::Url;

use crate::caldav::{Created, Dav, DavError, Member, Precondition, Stored};
use crate::config::CalendarConfig;
use crate::icalendar::{self, Deadline, Event, Timing};
use crate::state::{CalendarState, ExportedEvent, OwnedCollection, StateFile};

const REFRESH: Duration = Duration::from_secs(300);
const DEBOUNCE: Duration = Duration::from_secs(1);
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(600);
const RESTART: Duration = Duration::from_secs(60);
const COLORS: [&str; 6] = [
    "#4E70C2", "#E55561", "#4C663B", "#85539C", "#D08A2E", "#2E8C8C",
];

pub fn spawn(folder: PathBuf, state_file: StateFile, config: CalendarConfig) {
    thread::spawn(move || {
        loop {
            if let Err(error) = run(&folder, &state_file, &config) {
                eprintln!("warning: calendar export stopped: {error}; retrying in a minute");
            }
            thread::sleep(RESTART);
        }
    });
}

fn run(folder: &PathBuf, state_file: &StateFile, config: &CalendarConfig) -> Result<(), String> {
    let store =
        Store::open(folder, Box::new(SystemEnvironment)).map_err(|error| error.to_string())?;
    let (sender, changes) = mpsc::channel();
    let _watch = store
        .watch(move |_| {
            let _ = sender.send(());
        })
        .map_err(|error| error.to_string())?;
    let exporter = Exporter::new(config, &store, state_file);
    let mut backoff = FIRST_BACKOFF;
    loop {
        let wait = match exporter.cycle() {
            Ok(()) => {
                backoff = FIRST_BACKOFF;
                REFRESH
            }
            Err(DavError::Unavailable(detail)) => {
                if backoff == FIRST_BACKOFF {
                    eprintln!("warning: calendar: {detail}; retrying with backoff");
                }
                let wait = backoff;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                wait
            }
            Err(error) => {
                eprintln!("error: calendar: {error}");
                backoff = FIRST_BACKOFF;
                REFRESH
            }
        };
        match changes.recv_timeout(wait) {
            Ok(()) => while changes.recv_timeout(DEBOUNCE).is_ok() {},
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err("the folder watch stopped".to_string());
            }
        }
    }
}

pub struct Exporter<'a> {
    config: &'a CalendarConfig,
    store: &'a Store,
    state_file: &'a StateFile,
}

struct Ledger<'a> {
    file: &'a StateFile,
    saved: CalendarState,
    state: CalendarState,
}

impl Ledger<'_> {
    fn open(file: &StateFile) -> Result<Ledger<'_>, DavError> {
        let lock = file
            .lock()
            .map_err(|error| DavError::Failed(format!("cannot lock the state file: {error}")))?;
        let state = file.load(&lock).map_err(DavError::Failed)?.calendar;
        Ok(Ledger {
            file,
            saved: state.clone(),
            state,
        })
    }

    fn save(&mut self) -> Result<(), DavError> {
        if self.state == self.saved {
            return Ok(());
        }
        let failed =
            |error: String| DavError::Failed(format!("cannot write the state file: {error}"));
        let lock = self
            .file
            .lock()
            .map_err(|error| failed(error.to_string()))?;
        let mut full = self.file.load(&lock).map_err(failed)?;
        full.calendar = self.state.clone();
        self.file
            .save(&lock, &full)
            .map_err(|error| failed(error.to_string()))?;
        self.saved = self.state.clone();
        Ok(())
    }
}

impl<'a> Exporter<'a> {
    pub fn new(
        config: &'a CalendarConfig,
        store: &'a Store,
        state_file: &'a StateFile,
    ) -> Exporter<'a> {
        Exporter {
            config,
            store,
            state_file,
        }
    }

    pub fn cycle(&self) -> Result<(), DavError> {
        let password = fs::read_to_string(&self.config.password_file).map_err(|error| {
            DavError::Failed(format!(
                "cannot read {}: {error}",
                self.config.password_file.display()
            ))
        })?;
        let base = Url::parse(&self.config.url)
            .map_err(|error| DavError::Failed(format!("calendar.url: {error}")))?;
        let dav = Dav::new(&base, &self.config.username, password.trim())?;
        let mut ledger = Ledger::open(self.state_file)?;
        let home = self.home(&dav, &base, &mut ledger)?;

        let workspaces: Vec<String> = self
            .store
            .workspaces()
            .map_err(|error| DavError::Failed(error.to_string()))?
            .into_iter()
            .filter(|name| {
                self.config
                    .workspaces
                    .as_ref()
                    .is_none_or(|only| only.contains(name))
            })
            .collect();

        self.retire(&dav, &mut ledger, &workspaces)?;
        for (index, workspace) in workspaces.iter().enumerate() {
            let Some((collection, members)) =
                self.collection(&dav, &mut ledger, &home, workspace, index)?
            else {
                continue;
            };
            let exported = self.export(&dav, &mut ledger, workspace, &collection, members);
            ledger.save()?;
            exported?;
        }
        Ok(())
    }

    fn home(&self, dav: &Dav, base: &Url, ledger: &mut Ledger) -> Result<Url, DavError> {
        if let Some(home) = ledger
            .state
            .home
            .as_deref()
            .and_then(|home| Url::parse(home).ok())
            .filter(|home| dav.serves(home))
        {
            return Ok(home);
        }
        let home = dav.discover(base)?;
        ledger
            .state
            .collections
            .retain(|_, owned| owned.href.starts_with(home.as_str()));
        ledger
            .state
            .events
            .retain(|href, _| href.starts_with(home.as_str()));
        ledger.state.home = Some(home.to_string());
        ledger.save()?;
        Ok(home)
    }

    fn retire(
        &self,
        dav: &Dav,
        ledger: &mut Ledger,
        workspaces: &[String],
    ) -> Result<(), DavError> {
        let retired: Vec<String> = ledger
            .state
            .collections
            .keys()
            .filter(|name| !workspaces.contains(name))
            .cloned()
            .collect();
        for workspace in retired {
            let href = ledger.state.collections[&workspace].href.clone();
            let url =
                Url::parse(&href).map_err(|error| DavError::Failed(format!("{href}: {error}")))?;
            dav.delete(&url)?;
            ledger.state.collections.remove(&workspace);
            ledger
                .state
                .events
                .retain(|event, _| !event.starts_with(&href));
            ledger.save()?;
            eprintln!("calendar: deleted the calendar of workspace {workspace:?}");
        }
        Ok(())
    }

    fn collection(
        &self,
        dav: &Dav,
        ledger: &mut Ledger,
        home: &Url,
        workspace: &str,
        index: usize,
    ) -> Result<Option<(Url, Vec<Member>)>, DavError> {
        let name = format!("{}{workspace}", self.config.name_prefix);
        let color = COLORS[index % COLORS.len()];
        if let Some(owned) = ledger.state.collections.get(workspace) {
            let url = Url::parse(&owned.href)
                .map_err(|error| DavError::Failed(format!("{}: {error}", owned.href)))?;
            if let Some(members) = dav.members(&url)? {
                return Ok(Some((url, members)));
            }
            if let Created::ParentMissing = dav.make_calendar(&url, &name, color)? {
                return Err(self.lost_home(ledger, home));
            }
            return Ok(Some((url, Vec::new())));
        }

        let url = self.free_path(ledger, home, workspace);
        if dav.exists(&url)? {
            eprintln!(
                "error: calendar: {url} already exists and memo did not create it; not exporting workspace {workspace:?}"
            );
            return Ok(None);
        }
        ledger.state.collections.insert(
            workspace.to_string(),
            OwnedCollection {
                href: url.to_string(),
                added_at: crate::reconcile::now(),
            },
        );
        ledger.save()?;
        match dav.make_calendar(&url, &name, color)? {
            Created::New => {
                eprintln!("calendar: created {url} for workspace {workspace:?}");
                Ok(Some((url, Vec::new())))
            }
            Created::Exists => {
                ledger.state.collections.remove(workspace);
                ledger.save()?;
                eprintln!(
                    "error: calendar: {url} already exists and memo did not create it; not exporting workspace {workspace:?}"
                );
                Ok(None)
            }
            Created::ParentMissing => Err(self.lost_home(ledger, home)),
        }
    }

    fn lost_home(&self, ledger: &mut Ledger, home: &Url) -> DavError {
        ledger.state.home = None;
        match ledger.save() {
            Ok(()) => DavError::Unavailable(format!(
                "{home} is gone; discovering the calendar home again"
            )),
            Err(error) => error,
        }
    }

    fn free_path(&self, ledger: &Ledger, home: &Url, workspace: &str) -> Url {
        let slug = slug(workspace);
        (1..)
            .map(|attempt| match attempt {
                1 => format!("memo-{slug}/"),
                _ => format!("memo-{slug}-{attempt}/"),
            })
            .map(|path| home.join(&path).expect("a slug is a valid relative path"))
            .find(|url| {
                !ledger
                    .state
                    .collections
                    .values()
                    .any(|owned| owned.href == url.as_str())
            })
            .expect("some suffix is free")
    }

    fn deadlines(&self, workspace: &str) -> Result<BTreeMap<String, Event>, DavError> {
        let list = match self.store.handle(Request::Todos {
            workspace: workspace.to_string(),
        }) {
            Ok(Response::Todos(list)) => list,
            Ok(_) => return Err(DavError::Failed("unexpected reply to todos".to_string())),
            Err(error) => return Err(DavError::Failed(error.to_string())),
        };
        let timing = Timing {
            time_zone: &self.config.time_zone,
            timed_duration: self.config.timed_duration,
        };
        let stamp = jiff::Timestamp::now();
        list.open
            .iter()
            .chain(&list.later)
            .filter_map(|row| {
                let deadline = Deadline {
                    id: &row.id,
                    text: &row.text,
                    workspace,
                    due: &row.due.as_ref()?.value,
                };
                Some(
                    icalendar::event(&deadline, &timing, stamp)
                        .map(|event| (format!("{}.ics", row.id), event))
                        .map_err(DavError::Failed),
                )
            })
            .collect()
    }

    fn export(
        &self,
        dav: &Dav,
        ledger: &mut Ledger,
        workspace: &str,
        collection: &Url,
        members: Vec<Member>,
    ) -> Result<(), DavError> {
        let desired = self.deadlines(workspace)?;
        let mut on_server: HashMap<String, Member> = members
            .into_iter()
            .map(|member| (member.name.clone(), member))
            .collect();

        for (name, event) in &desired {
            let url = collection
                .join(name)
                .map_err(|error| DavError::Failed(format!("{name}: {error}")))?;
            let key = url.to_string();
            let known = ledger.state.events.get(&key);
            let precondition = match on_server.remove(name) {
                None => Precondition::Absent,
                Some(member) => {
                    let edited = matches!(
                        (known.and_then(|known| known.etag.as_ref()), &member.etag),
                        (Some(ours), Some(theirs)) if ours != theirs
                    );
                    match known {
                        Some(known) if known.hash == event.hash && !edited => {
                            if known.etag.is_none() && member.etag.is_some() {
                                ledger.state.events.insert(
                                    key,
                                    ExportedEvent {
                                        etag: member.etag,
                                        hash: event.hash.clone(),
                                    },
                                );
                            }
                            continue;
                        }
                        _ => Precondition::Matches(member.etag),
                    }
                }
            };
            match dav.put(&url, &event.body, &precondition)? {
                Stored::Written(etag) => {
                    ledger.state.events.insert(
                        key,
                        ExportedEvent {
                            etag,
                            hash: event.hash.clone(),
                        },
                    );
                }
                Stored::Conflict => {
                    ledger.state.events.remove(&key);
                }
                Stored::Refused(detail) => {
                    ledger.state.events.remove(&key);
                    eprintln!("error: calendar: {key}: {detail}");
                }
            }
        }

        for member in on_server.into_values() {
            dav.delete(&member.url)?;
        }
        ledger.state.events.retain(|key, _| {
            key.strip_prefix(collection.as_str())
                .is_none_or(|name| desired.contains_key(name))
        });
        Ok(())
    }
}

fn slug(workspace: &str) -> String {
    let mut slug = String::with_capacity(workspace.len());
    for character in workspace.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug
}
