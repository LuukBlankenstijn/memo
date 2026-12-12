use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, ETAG, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use memo_agent::caldav::DavError;
use memo_agent::calendar::Exporter;
use memo_agent::config::{CalendarConfig, Config, Paths};
use memo_agent::state::StateFile;
use memo_core::{Kind, Request as Core, Response as Reply, Store, SystemEnvironment};
use tempfile::TempDir;

const HOME: &str = "/dav/cal/luuk/";
const CREDENTIALS: &str = "Basic bHV1azpzZWNyZXQ=";

#[derive(Clone, Default)]
struct Calendar {
    properties: String,
    resources: BTreeMap<String, (String, String)>,
}

#[derive(Default)]
struct Fake {
    calendars: BTreeMap<String, Calendar>,
    requests: Vec<String>,
    deny: bool,
    well_known: Option<String>,
    etags: u64,
}

type Shared = Arc<Mutex<Fake>>;

fn multistatus(responses: &str) -> Response {
    (
        StatusCode::MULTI_STATUS,
        format!(
            "<?xml version=\"1.0\"?><multistatus xmlns=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">{responses}</multistatus>"
        ),
    )
        .into_response()
}

fn entry(href: &str, properties: &str) -> String {
    format!(
        "<response><href>{href}</href><propstat><prop>{properties}</prop><status>HTTP/1.1 200 OK</status></propstat></response>"
    )
}

fn split(path: &str) -> (&str, &str) {
    let cut = path.rfind('/').unwrap() + 1;
    (&path[..cut], &path[cut..])
}

impl Fake {
    fn next_etag(&mut self) -> String {
        self.etags += 1;
        format!("\"{}\"", self.etags)
    }

    fn propfind(&self, path: &str, depth: &str) -> Response {
        match path {
            "/.well-known/caldav" => {
                let target = self.well_known.as_deref().unwrap_or("/dav/").to_string();
                (StatusCode::TEMPORARY_REDIRECT, [(LOCATION, target)]).into_response()
            }
            "/dav/" => multistatus(&entry(
                path,
                "<current-user-principal><href>/principals/luuk/</href></current-user-principal>",
            )),
            "/principals/luuk/" => multistatus(&entry(
                path,
                &format!("<C:calendar-home-set><href>{HOME}</href></C:calendar-home-set>"),
            )),
            _ => {
                let Some(calendar) = self.calendars.get(path) else {
                    return StatusCode::NOT_FOUND.into_response();
                };
                let mut responses = entry(
                    path,
                    "<resourcetype><collection/><C:calendar/></resourcetype>",
                );
                if depth == "1" {
                    for (name, (_, etag)) in &calendar.resources {
                        responses.push_str(&entry(
                            &format!("{path}{name}"),
                            &format!("<resourcetype/><getetag>{etag}</getetag>"),
                        ));
                    }
                }
                multistatus(&responses)
            }
        }
    }

    fn make_calendar(&mut self, path: &str, body: String) -> Response {
        if self.calendars.contains_key(path) {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        if split(path.trim_end_matches('/')).0 != HOME {
            return StatusCode::CONFLICT.into_response();
        }
        self.calendars.insert(
            path.to_string(),
            Calendar {
                properties: body,
                resources: BTreeMap::new(),
            },
        );
        StatusCode::CREATED.into_response()
    }

    fn put(&mut self, path: &str, headers: &HeaderMap, body: String) -> Response {
        let (collection, name) = split(path);
        let etag = self.next_etag();
        let Some(calendar) = self.calendars.get_mut(collection) else {
            return StatusCode::CONFLICT.into_response();
        };
        let current = calendar.resources.get(name).map(|(_, etag)| etag.as_str());
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        if header("if-none-match") == Some("*") && current.is_some() {
            return StatusCode::PRECONDITION_FAILED.into_response();
        }
        if let Some(expected) = header("if-match")
            && current != Some(expected)
        {
            return StatusCode::PRECONDITION_FAILED.into_response();
        }
        calendar
            .resources
            .insert(name.to_string(), (body, etag.clone()));
        (StatusCode::CREATED, [(ETAG, etag)]).into_response()
    }

    fn delete(&mut self, path: &str) -> Response {
        if self.calendars.remove(path).is_some() {
            return StatusCode::NO_CONTENT.into_response();
        }
        let (collection, name) = split(path);
        match self
            .calendars
            .get_mut(collection)
            .and_then(|calendar| calendar.resources.remove(name))
        {
            Some(_) => StatusCode::NO_CONTENT.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}

async fn dav(State(fake): State<Shared>, request: Request) -> Response {
    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let mut fake = fake.lock().unwrap();
    fake.requests.push(format!("{method} {path}"));
    if fake.deny
        || headers
            .get(AUTHORIZATION)
            .is_none_or(|value| value != CREDENTIALS)
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let depth = headers
        .get("depth")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("infinity")
        .to_string();
    match method.as_str() {
        "PROPFIND" => fake.propfind(&path, &depth),
        "MKCALENDAR" => fake.make_calendar(&path, body),
        "PUT" => fake.put(&path, &headers, body),
        "DELETE" => fake.delete(&path),
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

struct Setup {
    dir: TempDir,
    store: Store,
    fake: Shared,
    url: String,
    runtime: tokio::runtime::Runtime,
}

impl Setup {
    fn new(workspaces: &[&str]) -> Setup {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let fake = Shared::default();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(dav).with_state(fake.clone());
        runtime.spawn(async move { axum::serve(listener, router).await.unwrap() });

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("password"), "secret\n").unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let store = Store::open(&data, Box::new(SystemEnvironment)).unwrap();
        for name in workspaces {
            store
                .handle(Core::CreateWorkspace {
                    name: name.to_string(),
                })
                .unwrap();
        }
        Setup {
            dir,
            store,
            fake,
            url,
            runtime,
        }
    }

    fn config(&self, extra: &str) -> CalendarConfig {
        let text = format!(
            "platform = \"server\"\n[folder]\npath = \"{data}\"\n\
             [registry]\nurl = \"https://registry.invalid\"\ncert_file = \"/c\"\nkey_file = \"/k\"\n\
             [calendar]\nurl = \"{url}\"\nusername = \"luuk\"\npassword_file = \"{password}\"\n{extra}",
            data = self.dir.path().join("data").display(),
            url = self.url,
            password = self.dir.path().join("password").display(),
        );
        Config::parse(&text, &Paths::from_env())
            .unwrap()
            .calendar
            .unwrap()
    }

    fn cycle_with(&self, config: &CalendarConfig) -> Result<(), DavError> {
        let state_file = StateFile::new(self.dir.path().join("agent.json"));
        Exporter::new(config, &self.store, &state_file).cycle()
    }

    fn cycle(&self) {
        self.cycle_with(&self.config("")).unwrap();
    }

    fn add(&self, workspace: &str, text: &str, due: Option<&str>) -> String {
        self.store
            .handle(Core::AddTodo {
                workspace: workspace.to_string(),
                text: text.to_string(),
                details: String::new(),
                due: due.map(str::to_string),
                priority: Default::default(),
            })
            .unwrap();
        match self
            .store
            .handle(Core::Todos {
                workspace: workspace.to_string(),
            })
            .unwrap()
        {
            Reply::Todos(list) => {
                list.open
                    .into_iter()
                    .find(|row| row.text == text)
                    .unwrap()
                    .id
            }
            _ => unreachable!(),
        }
    }

    fn take_requests(&self) -> Vec<String> {
        std::mem::take(&mut self.fake.lock().unwrap().requests)
    }

    fn take_writes(&self) -> Vec<String> {
        self.take_requests()
            .into_iter()
            .filter(|request| !request.starts_with("PROPFIND"))
            .collect()
    }

    fn calendar(&self, path: &str) -> Option<Calendar> {
        self.fake.lock().unwrap().calendars.get(path).cloned()
    }

    fn event(&self, collection: &str, id: &str) -> Option<String> {
        self.calendar(collection)?
            .resources
            .get(&format!("{id}.ics"))
            .map(|(body, _)| body.clone())
    }
}

#[test]
fn todos_hidden_until_later_still_reach_the_calendar() {
    let setup = Setup::new(&["Uni"]);
    let far = setup.add("Uni", "Thesis", Some("2099-06-30"));
    setup
        .store
        .handle(Core::SetShowFrom {
            workspace: "Uni".to_string(),
            id: far.clone(),
            show_from: Some("1mo".to_string()),
        })
        .unwrap();
    match setup
        .store
        .handle(Core::Todos {
            workspace: "Uni".to_string(),
        })
        .unwrap()
    {
        Reply::Todos(list) => assert_eq!(list.later.len(), 1, "the todo is hidden"),
        _ => unreachable!(),
    }

    setup.cycle();
    let event = setup.event("/dav/cal/luuk/memo-uni/", &far).unwrap();
    assert!(event.contains("DTSTART;VALUE=DATE:20990630\r\n"), "{event}");
}

#[test]
fn first_run_exports_every_due_todo_and_a_second_run_writes_nothing() {
    let setup = Setup::new(&["Uni", "Home Work", "home-work"]);
    let exam = setup.add("Uni", "Exam", Some("2026-12-14"));
    let essay = setup.add("Uni", "Essay, part 1; draft", Some("2026-03-29T10:00"));
    setup.add("Uni", "Someday", None);
    let old = setup.add("Uni", "Old", Some("2026-01-01"));
    setup
        .store
        .handle(Core::Complete {
            workspace: "Uni".to_string(),
            id: old,
        })
        .unwrap();
    let rent = setup.add("Home Work", "Pay rent", Some("2026-03-28T10:00"));

    setup.cycle();

    let uni = setup.calendar("/dav/cal/luuk/memo-uni/").unwrap();
    assert!(
        uni.properties
            .contains("<d:displayname>memo · Uni</d:displayname>"),
        "{}",
        uni.properties
    );
    assert!(uni.properties.contains("<c:comp name=\"VEVENT\"/>"));
    assert!(uni.properties.contains("calendar-color"));
    assert_eq!(uni.resources.len(), 2);
    let paths: Vec<String> = setup
        .fake
        .lock()
        .unwrap()
        .calendars
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        paths,
        [
            "/dav/cal/luuk/memo-home-work-2/",
            "/dav/cal/luuk/memo-home-work/",
            "/dav/cal/luuk/memo-uni/",
        ]
    );

    let exam = setup.event("/dav/cal/luuk/memo-uni/", &exam).unwrap();
    for line in [
        "DTSTART;VALUE=DATE:20261214\r\n",
        "DTEND;VALUE=DATE:20261215\r\n",
        "SUMMARY:Exam\r\n",
        "CATEGORIES:Uni\r\n",
        "TRANSP:TRANSPARENT\r\n",
        "PRODID:-//memo//calendar//EN\r\n",
    ] {
        assert!(exam.contains(line), "{line:?} missing from {exam}");
    }
    assert!(!exam.contains("VALARM"));

    let essay = setup.event("/dav/cal/luuk/memo-uni/", &essay).unwrap();
    assert!(
        essay.contains("SUMMARY:Essay\\, part 1\\; draft\r\n"),
        "{essay}"
    );
    assert!(
        essay.contains("DTSTART:20260329T080000Z\r\n"),
        "summer time: {essay}"
    );
    assert!(essay.contains("DTEND:20260329T080100Z\r\n"), "{essay}");
    let rent = setup
        .event("/dav/cal/luuk/memo-home-work/", &rent)
        .or_else(|| setup.event("/dav/cal/luuk/memo-home-work-2/", &rent))
        .unwrap();
    assert!(
        rent.contains("DTSTART:20260328T090000Z\r\n"),
        "winter time: {rent}"
    );

    setup.take_requests();
    setup.cycle();
    assert_eq!(
        setup.take_requests().len(),
        3,
        "an idle cycle is one PROPFIND per workspace"
    );
}

#[test]
fn todo_changes_rewrite_or_remove_exactly_their_event() {
    let setup = Setup::new(&["Uni"]);
    let exam = setup.add("Uni", "Exam", Some("2026-12-14"));
    let essay = setup.add("Uni", "Essay", Some("2026-12-20"));
    setup.cycle();
    setup.take_requests();
    let event = format!("/dav/cal/luuk/memo-uni/{exam}.ics");

    setup
        .store
        .handle(Core::EditTodo {
            workspace: "Uni".to_string(),
            id: exam.clone(),
            text: Some("Final exam".to_string()),
            details: None,
        })
        .unwrap();
    setup.cycle();
    assert_eq!(setup.take_writes(), [format!("PUT {event}")]);
    assert!(
        setup
            .event("/dav/cal/luuk/memo-uni/", &exam)
            .unwrap()
            .contains("SUMMARY:Final exam\r\n")
    );

    setup
        .store
        .handle(Core::SetDue {
            workspace: "Uni".to_string(),
            id: exam.clone(),
            due: Some("2026-12-15".to_string()),
        })
        .unwrap();
    setup.cycle();
    assert_eq!(setup.take_writes(), [format!("PUT {event}")]);

    setup
        .store
        .handle(Core::Complete {
            workspace: "Uni".to_string(),
            id: exam.clone(),
        })
        .unwrap();
    setup.cycle();
    assert_eq!(setup.take_writes(), [format!("DELETE {event}")]);

    setup
        .store
        .handle(Core::Delete {
            workspace: "Uni".to_string(),
            kind: Kind::Todo,
            id: essay.clone(),
        })
        .unwrap();
    setup.cycle();
    assert_eq!(
        setup.take_writes(),
        [format!("DELETE /dav/cal/luuk/memo-uni/{essay}.ics")]
    );
    assert!(
        setup
            .calendar("/dav/cal/luuk/memo-uni/")
            .unwrap()
            .resources
            .is_empty()
    );
}

#[test]
fn edits_made_in_a_client_are_overwritten_and_unknown_events_deleted() {
    let setup = Setup::new(&["Uni"]);
    let exam = setup.add("Uni", "Exam", Some("2026-12-14"));
    setup.cycle();
    {
        let mut fake = setup.fake.lock().unwrap();
        let etag = fake.next_etag();
        let calendar = fake.calendars.get_mut("/dav/cal/luuk/memo-uni/").unwrap();
        calendar.resources.insert(
            format!("{exam}.ics"),
            (
                "BEGIN:VCALENDAR\r\nSUMMARY:Moved\r\n".to_string(),
                etag.clone(),
            ),
        );
        calendar.resources.insert(
            "stranger.ics".to_string(),
            ("BEGIN:VCALENDAR\r\n".to_string(), etag),
        );
    }
    setup.take_requests();

    setup.cycle();
    let mut writes = setup.take_writes();
    writes.sort();
    assert_eq!(
        writes,
        [
            "DELETE /dav/cal/luuk/memo-uni/stranger.ics".to_string(),
            format!("PUT /dav/cal/luuk/memo-uni/{exam}.ics"),
        ]
    );
    assert!(
        setup
            .event("/dav/cal/luuk/memo-uni/", &exam)
            .unwrap()
            .contains("SUMMARY:Exam\r\n")
    );

    setup.cycle();
    assert!(setup.take_writes().is_empty());
}

#[test]
fn calendars_memo_did_not_create_are_never_touched() {
    let setup = Setup::new(&["Uni", "Work"]);
    setup.add("Uni", "Exam", Some("2026-12-14"));
    setup.add("Work", "Report", Some("2026-12-14"));
    let mine = Calendar {
        properties: "mine".to_string(),
        resources: BTreeMap::from([(
            "x.ics".to_string(),
            ("BEGIN:VCALENDAR\r\n".to_string(), "\"x\"".to_string()),
        )]),
    };
    setup
        .fake
        .lock()
        .unwrap()
        .calendars
        .insert("/dav/cal/luuk/memo-uni/".to_string(), mine);

    setup.cycle();
    setup.cycle();

    let writes = setup.take_writes();
    assert!(
        writes.iter().all(|write| !write.contains("memo-uni")),
        "{writes:?}"
    );
    let uni = setup.calendar("/dav/cal/luuk/memo-uni/").unwrap();
    assert_eq!(uni.properties, "mine");
    assert_eq!(uni.resources.keys().collect::<Vec<_>>(), ["x.ics"]);
    assert_eq!(
        setup
            .calendar("/dav/cal/luuk/memo-work/")
            .unwrap()
            .resources
            .len(),
        1
    );
}

#[test]
fn a_workspace_that_is_gone_or_no_longer_exported_loses_its_calendar() {
    let setup = Setup::new(&["Uni", "Work", "Home"]);
    setup.add("Work", "Report", Some("2026-12-14"));
    setup.cycle();
    setup.take_requests();

    setup
        .store
        .handle(Core::DeleteWorkspace {
            name: "Work".to_string(),
            force: true,
        })
        .unwrap();
    setup.cycle();
    assert_eq!(setup.take_writes(), ["DELETE /dav/cal/luuk/memo-work/"]);

    setup
        .cycle_with(&setup.config("workspaces = [\"Uni\"]\n"))
        .unwrap();
    assert_eq!(setup.take_writes(), ["DELETE /dav/cal/luuk/memo-home/"]);
    let paths: Vec<String> = setup
        .fake
        .lock()
        .unwrap()
        .calendars
        .keys()
        .cloned()
        .collect();
    assert_eq!(paths, ["/dav/cal/luuk/memo-uni/"]);
}

#[test]
fn refused_credentials_stop_the_cycle_without_writing() {
    let setup = Setup::new(&["Uni"]);
    setup.add("Uni", "Exam", Some("2026-12-14"));
    setup.fake.lock().unwrap().deny = true;

    let result = setup.cycle_with(&setup.config(""));
    assert!(matches!(result, Err(DavError::Denied(_))), "{result:?}");
    assert!(setup.take_writes().is_empty());

    setup.fake.lock().unwrap().deny = false;
    setup.cycle();
    assert_eq!(
        setup
            .calendar("/dav/cal/luuk/memo-uni/")
            .unwrap()
            .resources
            .len(),
        1
    );
}

#[test]
fn the_password_never_leaves_the_configured_host() {
    let setup = Setup::new(&["Uni"]);
    setup.add("Uni", "Exam", Some("2026-12-14"));
    let seen = Arc::new(Mutex::new(Vec::<bool>::new()));
    let listener = setup
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let elsewhere = format!("http://{}/dav/", listener.local_addr().unwrap());
    let record = seen.clone();
    let router = Router::new().fallback(move |headers: HeaderMap| async move {
        record
            .lock()
            .unwrap()
            .push(headers.contains_key(AUTHORIZATION));
        StatusCode::UNAUTHORIZED
    });
    setup
        .runtime
        .spawn(async move { axum::serve(listener, router).await.unwrap() });
    setup.fake.lock().unwrap().well_known = Some(elsewhere);

    let result = setup.cycle_with(&setup.config(""));
    assert!(
        matches!(result, Err(DavError::ForeignHost(_))),
        "{result:?}"
    );
    assert!(
        seen.lock().unwrap().is_empty(),
        "{:?}",
        seen.lock().unwrap()
    );
    assert!(setup.take_writes().is_empty());
}
