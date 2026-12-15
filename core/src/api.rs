use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{Error, ErrorCode, Result};
use crate::item::{Due, Item, Kind, Priority, parse_local};
use crate::mute::{self, Day, Hours, Schedule};
use crate::search::{self, SearchResults};
use crate::settings::{format_time, parse_time};
use crate::store::Store;
use crate::views::{self, Context, Sort};

const DEFAULT_SEARCH_LIMIT: u32 = 50;
const DUE_PATTERN: &str = r"^\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2})?)?$";
const LOCAL_PATTERN: &str = r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2})?$";
const SHOW_FROM_PATTERN: &str = r"^([1-9]\d{0,2}(d|w|mo)|\d{4}-\d{2}-\d{2})$";
const TIME_PATTERN: &str = r"^\d{2}:\d{2}$";
const MUTE_UNTIL_PATTERN: &str = r"^(forever|tomorrow|monday|tuesday|wednesday|thursday|friday|saturday|sunday|[1-9]\d{0,3}[mhdw]|\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2})?)?)$";
const HOURS_PATTERN: &str = r"^\d{2}:\d{2}-\d{2}:\d{2}$";

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, Deserialize, JsonSchema)]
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
        #[serde(default)]
        #[schemars(regex(pattern = DUE_PATTERN))]
        due: Option<String>,
        #[serde(default)]
        priority: Priority,
    },
    EditTodo {
        workspace: String,
        id: String,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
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
        #[schemars(regex(pattern = DUE_PATTERN))]
        due: Option<String>,
    },
    SetPriority {
        workspace: String,
        id: String,
        priority: Priority,
    },
    Snooze {
        workspace: String,
        id: String,
        #[schemars(regex(pattern = LOCAL_PATTERN))]
        until: String,
    },
    SetShowFrom {
        workspace: String,
        id: String,
        #[schemars(regex(pattern = SHOW_FROM_PATTERN))]
        show_from: Option<String>,
    },
    MoveTodo {
        workspace: String,
        id: String,
        position: u32,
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
        #[serde(default)]
        folder: Option<String>,
    },
    SetFolder {
        workspace: String,
        id: String,
        folder: Option<String>,
    },
    CreateFolder {
        workspace: String,
        path: String,
    },
    RenameFolder {
        workspace: String,
        path: String,
        new_path: String,
    },
    DeleteFolder {
        workspace: String,
        path: String,
    },
    EditNote {
        workspace: String,
        id: String,
        body: String,
        #[serde(default)]
        base: Option<String>,
    },
    SetCheck {
        workspace: String,
        kind: Kind,
        id: String,
        index: u32,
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
        #[serde(default)]
        workspace: Option<String>,
        #[serde(default)]
        limit: Option<u32>,
    },
    Reminders,
    Settings,
    SetReminderTime {
        #[schemars(regex(pattern = TIME_PATTERN))]
        time: String,
    },
    Mute {
        workspace: String,
        #[schemars(regex(pattern = MUTE_UNTIL_PATTERN))]
        until: String,
    },
    Unmute {
        workspace: String,
    },
    SetMuteSchedule {
        workspace: String,
        #[schemars(length(min = 1))]
        days: Option<Vec<Day>>,
        #[schemars(regex(pattern = HOURS_PATTERN))]
        hours: Option<String>,
    },
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Response {
    Workspaces(views::WorkspaceList),
    Todos(Box<views::TodoList>),
    Todo(Box<views::TodoDetail>),
    Notes(views::NoteList),
    Note(Box<views::NoteDetail>),
    Conflicts(views::ConflictList),
    Search(SearchResults),
    Reminders(views::Reminders),
    Settings(views::Settings),
    Deleted(views::Deleted),
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ErrorReply {
    pub error: ErrorBody,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
}

impl From<&Error> for ErrorReply {
    fn from(error: &Error) -> Self {
        ErrorReply {
            error: ErrorBody {
                code: error.code(),
                message: error.to_string(),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Reply {
    Ok(Response),
    Error(ErrorReply),
}

fn parse_due(due: Option<String>) -> Result<Option<Due>> {
    due.map(|due| due.parse().map_err(Error::InvalidArgument))
        .transpose()
}

fn parse_schedule(days: Option<Vec<Day>>, hours: Option<String>) -> Result<Option<Schedule>> {
    let hours = hours
        .map(|value| {
            Hours::parse(&value).ok_or_else(|| {
                Error::InvalidArgument(format!(
                    "invalid active hours {value:?}, expected HH:MM-HH:MM with different times"
                ))
            })
        })
        .transpose()?;
    let days = match days {
        Some(days) if days.is_empty() => {
            return Err(Error::InvalidArgument(
                "active days must not be empty".to_string(),
            ));
        }
        Some(days) => mute::in_week_order(&days),
        None => mute::DAYS.to_vec(),
    };
    let schedule = Schedule { days, hours };
    Ok((!schedule.every_day() || schedule.hours.is_some()).then_some(schedule))
}

impl Store {
    pub fn handle_json(&self, request: &str) -> Reply {
        let response = serde_json::from_str::<Request>(request)
            .map_err(|error| Error::InvalidArgument(format!("invalid request: {error}")))
            .and_then(|request| self.handle(request));
        match response {
            Ok(response) => Reply::Ok(response),
            Err(error) => Reply::Error(ErrorReply::from(&error)),
        }
    }

    pub fn handle(&self, request: Request) -> Result<Response> {
        let now = self.now();
        let reminder_time = self.reminder_time()?;
        let context = Context::new(&now, reminder_time);
        let context = &context;
        let todo_list = |workspace: &str| -> Result<Response> {
            let loaded = self.load_all(workspace, Kind::Todo)?;
            let sort = self.sort(workspace)?;
            let mute = self.mute(workspace)?;
            Ok(Response::Todos(Box::new(views::todo_list(
                workspace, loaded, sort, &mute, context,
            ))))
        };
        let todo = |workspace: &str, item: Item| -> Result<Response> {
            let conflict = self.has_conflict(workspace, Kind::Todo, &item.id)?;
            Ok(Response::Todo(Box::new(views::todo_detail(
                workspace, &item, conflict, context,
            ))))
        };
        let note = |workspace: &str, item: Item| -> Result<Response> {
            let conflict = self.has_conflict(workspace, Kind::Note, &item.id)?;
            Ok(Response::Note(Box::new(views::note_detail(
                workspace, &item, conflict, context,
            ))))
        };
        let note_list = |workspace: &str| -> Result<Response> {
            let loaded = self.load_all(workspace, Kind::Note)?;
            let listed = self.folders(workspace)?;
            Ok(Response::Notes(views::note_list(
                workspace, loaded, &listed, context,
            )))
        };
        let workspaces = || -> Result<Response> {
            let summaries = self
                .workspaces()?
                .into_iter()
                .map(|name| {
                    let todos = self.load_all(&name, Kind::Todo)?;
                    let notes = self.load_all(&name, Kind::Note)?;
                    let sort = self.sort(&name)?;
                    let mute = self.mute(&name)?;
                    Ok(views::workspace_summary(
                        &name, sort, &todos, &notes, &mute, context,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            let next_change = summaries
                .iter()
                .filter_map(|summary| summary.mute.next_change.clone())
                .min();
            Ok(Response::Workspaces(views::WorkspaceList {
                workspaces: summaries,
                next_change,
            }))
        };
        let conflicts = |workspace: &str| -> Result<Response> {
            let todos = self.load_all(workspace, Kind::Todo)?;
            let notes = self.load_all(workspace, Kind::Note)?;
            Ok(Response::Conflicts(views::conflict_list(
                workspace, todos, notes, context,
            )))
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
            Request::SetShowFrom {
                workspace,
                id,
                show_from,
            } => {
                let show_from = show_from
                    .map(|value| value.parse().map_err(Error::InvalidArgument))
                    .transpose()?;
                todo(&workspace, self.set_show_from(&workspace, &id, show_from)?)
            }
            Request::MoveTodo {
                workspace,
                id,
                position,
            } => {
                self.move_todo(&workspace, &id, position as usize, context)?;
                todo_list(&workspace)
            }
            Request::Notes { workspace } => note_list(&workspace),
            Request::Note { workspace, id } => {
                note(&workspace, self.load(&workspace, Kind::Note, &id)?)
            }
            Request::AddNote {
                workspace,
                body,
                folder,
            } => note(
                &workspace,
                self.add_note(&workspace, &body, folder.as_deref())?,
            ),
            Request::SetFolder {
                workspace,
                id,
                folder,
            } => note(
                &workspace,
                self.set_folder(&workspace, &id, folder.as_deref())?,
            ),
            Request::CreateFolder { workspace, path } => {
                self.create_folder(&workspace, &path)?;
                note_list(&workspace)
            }
            Request::RenameFolder {
                workspace,
                path,
                new_path,
            } => {
                self.rename_folder(&workspace, &path, &new_path)?;
                note_list(&workspace)
            }
            Request::DeleteFolder { workspace, path } => {
                self.delete_folder(&workspace, &path)?;
                note_list(&workspace)
            }
            Request::EditNote {
                workspace,
                id,
                body,
                base,
            } => note(
                &workspace,
                self.edit_note(&workspace, &id, &body, base.as_deref())?,
            ),
            Request::SetCheck {
                workspace,
                kind,
                id,
                index,
                checked,
            } => {
                let item = self.set_check(&workspace, kind, &id, index as usize, checked)?;
                match kind {
                    Kind::Todo => todo(&workspace, item),
                    Kind::Note => note(&workspace, item),
                }
            }
            Request::Delete {
                workspace,
                kind,
                id,
            } => {
                self.delete(&workspace, kind, &id)?;
                Ok(Response::Deleted(views::Deleted { ok: true }))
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
                Ok(Response::Search(search::search(
                    &query,
                    candidates,
                    limit.unwrap_or(DEFAULT_SEARCH_LIMIT) as usize,
                )))
            }
            Request::Reminders => {
                let todos = self
                    .workspaces()?
                    .into_iter()
                    .map(|name| {
                        let loaded = self.load_all(&name, Kind::Todo)?;
                        let mute = self.mute(&name)?;
                        Ok((name, loaded, mute))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Response::Reminders(views::reminders(todos, context)))
            }
            Request::Settings => Ok(Response::Settings(views::Settings {
                reminder_time: format_time(reminder_time),
            })),
            Request::SetReminderTime { time } => {
                let parsed = parse_time(&time).ok_or_else(|| {
                    Error::InvalidArgument(format!("invalid time {time:?}, expected HH:MM"))
                })?;
                self.set_reminder_time(parsed)?;
                Ok(Response::Settings(views::Settings {
                    reminder_time: format_time(parsed),
                }))
            }
            Request::Mute { workspace, until } => {
                let until =
                    mute::parse_until(&until, context.local).map_err(Error::InvalidArgument)?;
                let muted = self.mute(&workspace)?.muted(context.local, until);
                self.set_mute(&workspace, &muted)?;
                workspaces()
            }
            Request::Unmute { workspace } => {
                let current = self.mute(&workspace)?;
                if current.is_muted(context.local) {
                    self.set_mute(&workspace, &current.unmuted(context.local))?;
                }
                workspaces()
            }
            Request::SetMuteSchedule {
                workspace,
                days,
                hours,
            } => {
                let schedule = parse_schedule(days, hours)?;
                let scheduled = self.mute(&workspace)?.scheduled_as(schedule);
                self.set_mute(&workspace, &scheduled)?;
                workspaces()
            }
        }
    }
}
