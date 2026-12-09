use std::collections::BTreeSet;
use std::path::{Component, Path};
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, Debouncer, new_debouncer};
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::store::{Store, list_workspaces};

const DEBOUNCE: Duration = Duration::from_millis(200);

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Changes {
    pub workspaces: bool,
    pub changed: Vec<String>,
}

pub struct Watch {
    _debouncer: Debouncer<RecommendedWatcher>,
}

impl Store {
    pub fn watch(
        &self,
        mut on_change: impl FnMut(Result<Changes>) + Send + 'static,
    ) -> Result<Watch> {
        let root = self.root().to_path_buf();
        let watched = root.clone();
        let handler = move |result: DebounceEventResult| {
            let changes = match result {
                Ok(DebouncedEventBatch::Events(events)) => Ok(classify(
                    &root,
                    events.iter().map(|event| event.path.as_path()),
                )),
                Ok(_) => list_workspaces(&root).map(|changed| Changes {
                    workspaces: true,
                    changed,
                }),
                Err(error) => Err(Error::Watch(error.to_string())),
            };
            if changes
                .as_ref()
                .is_ok_and(|changes| *changes == Changes::default())
            {
                return;
            }
            on_change(changes);
        };
        let watch_error =
            |error: notify_debouncer_mini::notify::Error| Error::Watch(error.to_string());
        let mut debouncer = new_debouncer(DEBOUNCE, handler).map_err(watch_error)?;
        debouncer
            .watcher()
            .watch(&watched, RecursiveMode::Recursive)
            .map_err(watch_error)?;
        Ok(Watch {
            _debouncer: debouncer,
        })
    }
}

fn hidden(name: &str) -> bool {
    name.starts_with(['.', '~'])
}

fn classify<'a>(root: &Path, paths: impl Iterator<Item = &'a Path>) -> Changes {
    let mut workspaces = false;
    let mut changed = BTreeSet::new();
    for path in paths {
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let parts: Option<Vec<&str>> = relative
            .components()
            .map(|component| match component {
                Component::Normal(part) => part.to_str(),
                _ => None,
            })
            .collect();
        match parts.as_deref() {
            Some([]) => workspaces = true,
            Some([first, ..]) if hidden(first) => {}
            Some([_]) => workspaces = true,
            Some([workspace, .., last]) if !hidden(last) => {
                changed.insert(workspace.to_string());
            }
            _ => {}
        }
    }
    Changes {
        workspaces,
        changed: changed.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_paths_by_workspace_and_skips_temp_files() {
        let root = Path::new("/data/memo");
        let paths = [
            "/data/memo/work/todo/A.md",
            "/data/memo/work/todo/.memo-X.tmp",
            "/data/memo/work/notes/.syncthing.B.md.tmp",
            "/data/memo/personal/notes/B.md",
            "/data/memo/work/settings.md",
            "/data/memo/.stfolder",
            "/data/memo/.stversions/work/todo/A.md",
            "/elsewhere/file.md",
        ];
        let changes = classify(root, paths.iter().map(Path::new));
        assert_eq!(
            changes,
            Changes {
                workspaces: false,
                changed: vec!["personal".into(), "work".into()],
            }
        );
        let root_level = ["/data/memo/settings.md", "/data/memo/ideas"];
        assert!(classify(root, root_level.iter().map(Path::new)).workspaces);
        let hidden_only = ["/data/memo/work/todo/.memo-Y.tmp"];
        assert_eq!(
            classify(root, hidden_only.iter().map(Path::new)),
            Changes::default()
        );
    }
}
