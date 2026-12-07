use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::item::{Due, Kind, Priority, parse_local};
use crate::search;
use crate::settings::{format_time, parse_time};
use crate::store::Store;
use crate::views::{self, Context, Sort};

const DEFAULT_SEARCH_LIMIT: usize = 50;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Workspaces,
    CreateWorkspace {
        name: String,
    },
    RenameWorkspace {
        name: String,
        new_name: String,
    },
    DeleteWorkspace {
        name: String,
        #[serde(default)]
        force: bool,
    },
    Todos {
        workspace: String,
    },
    SetSort {
        workspace: String,
        sort: Sort,
    },
    Todo {
        workspace: String,
        id: String,
    },
    AddTodo {
        workspace: String,
        text: String,
        #[serde(default)]
        details: String,
        due: Option<String>,
        priority: Option<Priority>,
    },
    EditTodo {
        workspace: String,
        id: String,
        text: Option<String>,
        details: Option<String>,
    },
    Complete {
        workspace: String,
        id: String,
    },
    Reopen {
        workspace: String,
        id: String,
    },
    SetDue {
        workspace: String,
        id: String,
        due: Option<String>,
    },
    SetPriority {
        workspace: String,
        id: String,
        priority: Option<Priority>,
    },
    Snooze {
        workspace: String,
        id: String,
        until: String,
    },
    MoveTodo {
        workspace: String,
        id: String,
        position: usize,
    },
    Notes {
        workspace: String,
    },
    Note {
        workspace: String,
        id: String,
    },
    AddNote {
        workspace: String,
        body: String,
    },
    EditNote {
        workspace: String,
        id: String,
        body: String,
    },
    SetCheck {
        workspace: String,
        id: String,
        index: usize,
        checked: bool,
    },
    Delete {
        workspace: String,
        kind: Kind,
        id: String,
    },
    MoveToWorkspace {
        workspace: String,
        kind: Kind,
        id: String,
        to: String,
    },
    Conflicts {
        workspace: String,
    },
    ResolveConflict {
        workspace: String,
        kind: Kind,
        id: String,
        keep: String,
    },
    Search {
        query: String,
        workspace: Option<String>,
        limit: Option<usize>,
    },
    Reminders,
    Settings,
    SetReminderTime {
        time: String,
    },
}

fn parse_due(due: Option<String>) -> Result<Option<Due>> {
    due.map(|due| due.parse().map_err(Error::InvalidArgument))
        .transpose()
}

fn to_value(view: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(view).expect("view models serialize"))
}

impl Store {
    pub fn handle_json(&self, request: &str) -> String {
        let response = serde_json::from_str::<Request>(request)
            .map_err(|error| Error::InvalidArgument(format!("invalid request: {error}")))
            .and_then(|request| self.handle(request))
            .unwrap_or_else(
                |error| json!({ "error": { "code": error.code(), "message": error.to_string() } }),
            );
        response.to_string()
    }

    pub fn handle(&self, request: Request) -> Result<Value> {
        let now = self.now();
        let reminder_time = self.reminder_time()?;
        let context = Context::new(&now, reminder_time);
        let context = &context;
        let todo_list = |workspace: &str| -> Result<Value> {
            let loaded = self.load_all(workspace, Kind::Todo)?;
            let sort = self.sort(workspace)?;
            to_value(views::todo_list(workspace, loaded, sort, context))
        };
        let todo = |workspace: &str, item: crate::item::Item| -> Result<Value> {
            let conflict = self.has_conflict(workspace, Kind::Todo, &item.id)?;
            to_value(views::todo_detail(workspace, &item, conflict, context))
        };
        let note = |workspace: &str, item: crate::item::Item| -> Result<Value> {
            let conflict = self.has_conflict(workspace, Kind::Note, &item.id)?;
            to_value(views::note_detail(workspace, &item, conflict, context))
        };
        let workspaces = || -> Result<Value> {
            let summaries = self
                .workspaces()?
                .into_iter()
                .map(|name| {
                    let todos = self.load_all(&name, Kind::Todo)?;
                    let notes = self.load_all(&name, Kind::Note)?;
                    let sort = self.sort(&name)?;
                    Ok(views::workspace_summary(
                        &name, sort, &todos, &notes, context,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            to_value(views::WorkspaceList {
                workspaces: summaries,
            })
        };
        let conflicts = |workspace: &str| -> Result<Value> {
            let todos = self.load_all(workspace, Kind::Todo)?;
            let notes = self.load_all(workspace, Kind::Note)?;
            to_value(views::conflict_list(workspace, todos, notes, context))
        };
        match request {
            Request::Workspaces => workspaces(),
            Request::CreateWorkspace { name } => {
                self.create_workspace(&name)?;
                workspaces()
            }
            Request::RenameWorkspace { name, new_name } => {
                self.rename_workspace(&name, &new_name)?;
                workspaces()
            }
            Request::DeleteWorkspace { name, force } => {
                self.delete_workspace(&name, force)?;
                workspaces()
            }
            Request::Todos { workspace } => todo_list(&workspace),
            Request::SetSort { workspace, sort } => {
                self.set_sort(&workspace, sort)?;
                todo_list(&workspace)
            }
            Request::Todo { workspace, id } => {
                todo(&workspace, self.load(&workspace, Kind::Todo, &id)?)
            }
            Request::AddTodo {
                workspace,
                text,
                details,
                due,
                priority,
            } => {
                let item = self.add_todo(&workspace, &text, &details, parse_due(due)?, priority)?;
                todo(&workspace, item)
            }
            Request::EditTodo {
                workspace,
                id,
                text,
                details,
            } => todo(
                &workspace,
                self.edit_todo(&workspace, &id, text.as_deref(), details.as_deref())?,
            ),
            Request::Complete { workspace, id } => {
                todo(&workspace, self.set_done(&workspace, &id, true)?)
            }
            Request::Reopen { workspace, id } => {
                todo(&workspace, self.set_done(&workspace, &id, false)?)
            }
            Request::SetDue { workspace, id, due } => {
                todo(&workspace, self.set_due(&workspace, &id, parse_due(due)?)?)
            }
            Request::SetPriority {
                workspace,
                id,
                priority,
            } => todo(&workspace, self.set_priority(&workspace, &id, priority)?),
            Request::Snooze {
                workspace,
                id,
                until,
            } => {
                let until = parse_local(&until).map_err(Error::InvalidArgument)?;
                todo(&workspace, self.snooze(&workspace, &id, until)?)
            }
            Request::MoveTodo {
                workspace,
                id,
                position,
            } => {
                self.move_todo(&workspace, &id, position)?;
                todo_list(&workspace)
            }
            Request::Notes { workspace } => {
                let loaded = self.load_all(&workspace, Kind::Note)?;
                to_value(views::note_list(&workspace, loaded, context))
            }
            Request::Note { workspace, id } => {
                note(&workspace, self.load(&workspace, Kind::Note, &id)?)
            }
            Request::AddNote { workspace, body } => {
                note(&workspace, self.add_note(&workspace, &body)?)
            }
            Request::EditNote {
                workspace,
                id,
                body,
            } => note(&workspace, self.edit_note(&workspace, &id, &body)?),
            Request::SetCheck {
                workspace,
                id,
                index,
                checked,
            } => note(&workspace, self.set_check(&workspace, &id, index, checked)?),
            Request::Delete {
                workspace,
                kind,
                id,
            } => {
                self.delete(&workspace, kind, &id)?;
                Ok(json!({ "ok": true }))
            }
            Request::MoveToWorkspace {
                workspace,
                kind,
                id,
                to,
            } => {
                self.move_to_workspace(&workspace, kind, &id, &to)?;
                let item = self.load(&to, kind, &id)?;
                match kind {
                    Kind::Todo => todo(&to, item),
                    Kind::Note => note(&to, item),
                }
            }
            Request::Conflicts { workspace } => conflicts(&workspace),
            Request::ResolveConflict {
                workspace,
                kind,
                id,
                keep,
            } => {
                self.resolve_conflict(&workspace, kind, &id, &keep)?;
                conflicts(&workspace)
            }
            Request::Search {
                query,
                workspace,
                limit,
            } => {
                let names = match workspace {
                    Some(workspace) => vec![workspace],
                    None => self.workspaces()?,
                };
                let mut candidates = Vec::new();
                for name in names {
                    for kind in [Kind::Todo, Kind::Note] {
                        let loaded = self.load_all(&name, kind)?;
                        candidates
                            .extend(loaded.items.into_iter().map(|item| (name.clone(), item)));
                    }
                }
                to_value(search::search(
                    &query,
                    candidates,
                    limit.unwrap_or(DEFAULT_SEARCH_LIMIT),
                ))
            }
            Request::Reminders => {
                let todos = self
                    .workspaces()?
                    .into_iter()
                    .map(|name| {
                        let loaded = self.load_all(&name, Kind::Todo)?;
                        Ok((name, loaded))
                    })
                    .collect::<Result<Vec<_>>>()?;
                to_value(views::reminders(todos, context))
            }
            Request::Settings => to_value(views::Settings {
                reminder_time: format_time(reminder_time),
            }),
            Request::SetReminderTime { time } => {
                let parsed = parse_time(&time).ok_or_else(|| {
                    Error::InvalidArgument(format!("invalid time {time:?}, expected HH:MM"))
                })?;
                self.set_reminder_time(parsed)?;
                to_value(views::Settings {
                    reminder_time: format_time(parsed),
                })
            }
        }
    }
}
