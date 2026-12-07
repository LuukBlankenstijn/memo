use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jiff::ZonedDateTime;
use memo_core::{Config, Environment, Store};
use serde_json::{Map, Value};

struct FixtureEnvironment {
    now: Mutex<ZonedDateTime>,
    ids: Mutex<VecDeque<String>>,
}

struct Shared(Arc<FixtureEnvironment>);

impl Environment for Shared {
    fn now(&self) -> ZonedDateTime {
        self.0.now.lock().unwrap().clone()
    }

    fn new_id(&self) -> String {
        self.0
            .ids
            .lock()
            .unwrap()
            .pop_front()
            .expect("fixture lists enough ids")
    }
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/fixtures")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn parse_now(value: &Value) -> ZonedDateTime {
    value
        .as_str()
        .expect("now is a string")
        .parse()
        .expect("now is an RFC 9557 date-time")
}

fn run(fixture_dir: &Path, bless: bool) -> Vec<String> {
    let fixture_path = fixture_dir.join("fixture.json");
    let mut fixture: Value =
        serde_json::from_str(&fs::read_to_string(&fixture_path).unwrap()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("memo");
    copy_tree(&fixture_dir.join("data"), &root);
    let ids = fixture["ids"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .map(|id| id.as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default();
    let environment = Arc::new(FixtureEnvironment {
        now: Mutex::new(parse_now(&fixture["now"])),
        ids: Mutex::new(ids),
    });
    let config: Config = fixture
        .get("config")
        .map(|config| serde_json::from_value(config.clone()).unwrap())
        .unwrap_or_default();
    let store = Store::open(&root, config, Box::new(Shared(environment.clone()))).unwrap();
    let mut failures = Vec::new();
    let name = fixture_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let steps = fixture["steps"].as_array_mut().expect("fixture has steps");
    for (index, step) in steps.iter_mut().enumerate() {
        if let Some(now) = step.get("now") {
            *environment.now.lock().unwrap() = parse_now(now);
        }
        let request = step["request"].to_string();
        let mut response: Value = serde_json::from_str(&store.handle_json(&request)).unwrap();
        if let Some(error) = response.get_mut("error").and_then(Value::as_object_mut) {
            assert!(
                error.remove("message").is_some_and(|m| m.is_string()),
                "errors carry a message"
            );
        }
        let label = format!("{name} step {index} {request}");
        if bless {
            step["response"] = response;
        } else if step["response"] != response {
            failures.push(format!(
                "{label}\nexpected: {}\nactual:   {}",
                step["response"], response
            ));
        }
        let Some(files) = step.get_mut("files").and_then(Value::as_object_mut) else {
            continue;
        };
        let mut actual_files = Map::new();
        for path in files.keys() {
            let content = fs::read_to_string(root.join(path)).ok();
            actual_files.insert(path.clone(), content.map_or(Value::Null, Value::String));
        }
        if bless {
            *files = actual_files;
        } else if *files != actual_files {
            failures.push(format!(
                "{label}\nexpected files: {}\nactual files:   {}",
                Value::Object(files.clone()),
                Value::Object(actual_files)
            ));
        }
    }
    if bless {
        fs::write(
            &fixture_path,
            serde_json::to_string_pretty(&fixture).unwrap() + "\n",
        )
        .unwrap();
    }
    failures
}

#[test]
fn conformance_fixtures() {
    let bless = std::env::var_os("MEMO_BLESS").is_some();
    let mut dirs: Vec<PathBuf> = fs::read_dir(fixtures_dir())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("fixture.json").is_file())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "no fixtures found");
    let failures: Vec<String> = dirs.iter().flat_map(|dir| run(dir, bless)).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
