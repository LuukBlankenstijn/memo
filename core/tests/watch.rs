use std::sync::mpsc;
use std::time::Duration;

use memo_core::{Changes, Store, SystemEnvironment};

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn reports_item_and_workspace_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("memo"), Box::new(SystemEnvironment)).unwrap();
    store.create_workspace("work").unwrap();
    let (sender, receiver) = mpsc::channel();
    let _watch = store
        .watch(move |changes| sender.send(changes.unwrap()).unwrap())
        .unwrap();

    store
        .add_todo("work", "Watched", "", None, Default::default())
        .unwrap();
    assert_eq!(
        receiver.recv_timeout(WAIT).unwrap(),
        Changes {
            workspaces: false,
            changed: vec!["work".into()],
        }
    );
    store.create_workspace("ideas").unwrap();
    assert!(receiver.recv_timeout(WAIT).unwrap().workspaces);

    store.add_note("ideas", "# Watched too", None).unwrap();
    let changes = receiver.recv_timeout(WAIT).unwrap();
    assert_eq!(changes.changed, ["ideas"]);
}
