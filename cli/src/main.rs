mod render;
mod resolve;

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use memo_core::views::{ConflictView, NoteDetail, NoteRow, Sort, TodoList, TodoRow};
use memo_core::{
    Block, Day, Error, ErrorReply, Inline, Kind, Priority, Reply, Request, Response, Result, Store,
    SystemEnvironment,
};
use serde::Serialize;

use crate::resolve::pick;

#[derive(Parser)]
#[command(name = "memo", version, about = "Notes and todos in workspaces")]
struct Cli {
    #[arg(
        long,
        global = true,
        value_name = "DIR",
        help = "Data folder [default: $XDG_DATA_HOME/memo]"
    )]
    data: Option<PathBuf>,
    #[arg(long, global = true, help = "Print the JSON reply instead of text")]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "List workspaces")]
    Workspaces,
    #[command(subcommand, about = "Create, rename or delete a workspace")]
    Workspace(WorkspaceCommand),
    #[command(about = "List the todos of a workspace")]
    Todos {
        workspace: String,
        #[arg(long, help = "Include done todos")]
        all: bool,
    },
    #[command(about = "Add a todo")]
    Add {
        workspace: String,
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        #[arg(long, help = "YYYY-MM-DD or YYYY-MM-DDTHH:MM")]
        due: Option<String>,
        #[arg(long, value_enum)]
        priority: Option<PriorityArg>,
        #[arg(long)]
        details: Option<String>,
    },
    #[command(about = "Complete a todo")]
    Done { workspace: String, todo: String },
    #[command(about = "Reopen a done todo")]
    Reopen { workspace: String, todo: String },
    #[command(about = "Change the text or details of a todo")]
    Edit {
        workspace: String,
        todo: String,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        details: Option<String>,
    },
    #[command(about = "Set or clear the due date of a todo")]
    Due {
        workspace: String,
        todo: String,
        #[arg(help = "YYYY-MM-DD, YYYY-MM-DDTHH:MM or none")]
        due: String,
    },
    #[command(about = "Set the priority of a todo")]
    Priority {
        workspace: String,
        todo: String,
        #[arg(value_enum)]
        priority: PriorityArg,
    },
    #[command(about = "Snooze the reminder of a todo")]
    Snooze {
        workspace: String,
        todo: String,
        #[arg(help = "YYYY-MM-DDTHH:MM")]
        until: String,
    },
    #[command(about = "Hide a todo from the list until a date or a time before its due date")]
    ShowFrom {
        workspace: String,
        todo: String,
        #[arg(help = "3d, 2w, 1mo (before due), YYYY-MM-DD, or none")]
        show_from: String,
    },
    #[command(about = "Move a todo in the manual order")]
    Move {
        workspace: String,
        todo: String,
        #[arg(help = "New position, 1 is the top", value_parser = clap::value_parser!(u32).range(1..))]
        position: u32,
    },
    #[command(about = "Set how the todos of a workspace are sorted")]
    Sort {
        workspace: String,
        #[arg(value_enum)]
        sort: SortArg,
    },
    #[command(about = "Mute a workspace: no counts, badges or reminders")]
    Mute {
        workspace: String,
        #[arg(
            help = "30m, 3h, 2d, 1w, tomorrow, monday…sunday (00:00), YYYY-MM-DD, YYYY-MM-DDTHH:MM or forever"
        )]
        until: String,
    },
    #[command(about = "Unmute a workspace; outside its active hours, until they next mute it")]
    Unmute { workspace: String },
    #[command(about = "Mute a workspace outside its active days and hours")]
    ActiveHours {
        workspace: String,
        #[arg(
            required = true,
            num_args = 1..=2,
            help = "Days (mon-fri, sat,sun or daily) and/or hours (08:00-18:00), or none to remove"
        )]
        schedule: Vec<String>,
    },
    #[command(about = "Delete a todo")]
    Rm { workspace: String, todo: String },
    #[command(about = "List the notes of a workspace")]
    Notes { workspace: String },
    #[command(subcommand, about = "Show, add, edit, tick or delete a note")]
    Note(NoteCommand),
    #[command(about = "Search todos and notes")]
    Search {
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
        #[arg(long, short)]
        workspace: Option<String>,
    },
    #[command(about = "Show due and upcoming reminders")]
    Reminders,
    #[command(about = "Show or set the reminder time of date-only due dates")]
    ReminderTime {
        #[arg(help = "HH:MM")]
        time: Option<String>,
    },
    #[command(about = "List conflicting versions in a workspace")]
    Conflicts { workspace: String },
    #[command(about = "Keep one version of a conflicting todo or note")]
    Resolve {
        workspace: String,
        item: String,
        #[arg(long, help = "current, or the device or file name of a conflict copy")]
        keep: String,
    },
    #[command(about = "Answer a JSON request, or one per stdin line without REQUEST")]
    Json { request: Option<String> },
    #[command(about = "Print one JSON line per batch of changes in the data folder")]
    Watch,
    #[command(
        about = "Typeset LaTeX formulas to PNG files in the cache folder; prints a JSON array of {path, width, height, baseline} or null per formula"
    )]
    Formulas {
        #[arg(long, help = "Font size in logical pixels")]
        size: f32,
        #[arg(long, default_value_t = 1.0, help = "Device pixel ratio")]
        scale: f32,
        #[arg(long, help = "Glyph colour as #RRGGBB")]
        color: String,
        #[arg(required = true, num_args = 1..)]
        latex: Vec<String>,
    },
}

#[derive(Subcommand)]
enum WorkspaceCommand {
    #[command(about = "Create a workspace")]
    Add { name: String },
    #[command(about = "Rename a workspace")]
    Rename { name: String, new_name: String },
    #[command(about = "Delete a workspace")]
    Rm {
        name: String,
        #[arg(long, help = "Also when it still has todos or notes")]
        force: bool,
    },
}

#[derive(Subcommand)]
enum NoteCommand {
    #[command(about = "Show a note")]
    Show { workspace: String, note: String },
    #[command(about = "Add a note from the arguments, stdin or $EDITOR")]
    Add {
        workspace: String,
        text: Vec<String>,
    },
    #[command(about = "Edit a note in $EDITOR")]
    Edit { workspace: String, note: String },
    #[command(about = "Tick a checklist item, by number or text")]
    Check {
        workspace: String,
        note: String,
        item: String,
        #[arg(long, help = "Untick instead")]
        off: bool,
    },
    #[command(about = "Delete a note")]
    Rm { workspace: String, note: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum PriorityArg {
    Low,
    Medium,
    High,
}

impl From<PriorityArg> for Priority {
    fn from(priority: PriorityArg) -> Priority {
        match priority {
            PriorityArg::Low => Priority::Low,
            PriorityArg::Medium => Priority::Medium,
            PriorityArg::High => Priority::High,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum SortArg {
    Priority,
    Due,
    Manual,
}

impl From<SortArg> for Sort {
    fn from(sort: SortArg) -> Sort {
        match sort {
            SortArg::Priority => Sort::Priority,
            SortArg::Due => Sort::Due,
            SortArg::Manual => Sort::Manual,
        }
    }
}

macro_rules! expect {
    ($response:expr, $variant:path) => {
        match $response {
            $variant(view) => view,
            other => unreachable!("unexpected response {other:?}"),
        }
    };
}

enum Todos {
    Open,
    Done,
    All,
}

fn todo_list(store: &Store, workspace: &str) -> Result<TodoList> {
    let request = Request::Todos {
        workspace: workspace.to_string(),
    };
    Ok(*expect!(store.handle(request)?, Response::Todos))
}

fn find_todo(store: &Store, workspace: &str, reference: &str, which: Todos) -> Result<String> {
    let list = todo_list(store, workspace)?;
    let rows: Vec<TodoRow> = match which {
        Todos::Open => list.open.into_iter().chain(list.later).collect(),
        Todos::Done => list.done,
        Todos::All => list
            .open
            .into_iter()
            .chain(list.later)
            .chain(list.done)
            .collect(),
    };
    let row = pick(reference, "todo", &rows, |row| &row.id, |row| &row.text)?;
    Ok(row.id.clone())
}

fn find_note(store: &Store, workspace: &str, reference: &str) -> Result<String> {
    let request = Request::Notes {
        workspace: workspace.to_string(),
    };
    let notes: Vec<NoteRow> = expect!(store.handle(request)?, Response::Notes).notes;
    let row = pick(reference, "note", &notes, |row| &row.id, |row| &row.title)?;
    Ok(row.id.clone())
}

fn load_note(store: &Store, workspace: &str, id: String) -> Result<NoteDetail> {
    let request = Request::Note {
        workspace: workspace.to_string(),
        id,
    };
    Ok(*expect!(store.handle(request)?, Response::Note))
}

fn inline_text(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text { text } | Inline::Code { text } => text.clone(),
            Inline::Emphasis { content }
            | Inline::Strong { content }
            | Inline::Strikethrough { content }
            | Inline::Link { content, .. } => inline_text(content),
            Inline::Break => " ".to_string(),
            Inline::Math { text } => text.clone(),
        })
        .collect()
}

fn checklist_items(blocks: &[Block], items: &mut Vec<(u32, String)>) {
    for block in blocks {
        match block {
            Block::List { items: list, .. } => {
                for item in list {
                    if let Some(check) = item.check {
                        let text = match item.blocks.first() {
                            Some(Block::Paragraph { content }) => inline_text(content),
                            _ => String::new(),
                        };
                        items.push((check.index, text));
                    }
                    checklist_items(&item.blocks, items);
                }
            }
            Block::Quote { blocks } => checklist_items(blocks, items),
            _ => {}
        }
    }
}

fn find_check(note: &NoteDetail, reference: &str) -> Result<u32> {
    let mut items = Vec::new();
    checklist_items(&note.blocks, &mut items);
    items.sort_by_key(|(index, _)| *index);
    if let Ok(number) = reference.parse::<usize>() {
        return number
            .checked_sub(1)
            .and_then(|position| items.get(position))
            .map(|(index, _)| *index)
            .ok_or_else(|| Error::NotFound(format!("checklist item {number}")));
    }
    let (index, _) = pick(reference, "checklist item", &items, |_| "", |item| &item.1)?;
    Ok(*index)
}

fn find_conflict<'a>(conflicts: &'a [ConflictView], reference: &str) -> Result<&'a ConflictView> {
    let title = |conflict: &ConflictView| -> String {
        conflict
            .current
            .as_ref()
            .or(conflict.copies.first().map(|copy| &copy.version))
            .map(|version| version.title.clone())
            .unwrap_or_default()
    };
    let titles: Vec<(&ConflictView, String)> = conflicts
        .iter()
        .map(|conflict| (conflict, title(conflict)))
        .collect();
    let (conflict, _) = pick(
        reference,
        "conflicting item",
        &titles,
        |entry| &entry.0.id,
        |entry| &entry.1,
    )?;
    Ok(conflict)
}

fn keep_choice(conflict: &ConflictView, keep: &str) -> Result<String> {
    if keep == "current" {
        return Ok(keep.to_string());
    }
    let copies: Vec<&str> = conflict
        .copies
        .iter()
        .filter(|copy| copy.file == keep || copy.device.eq_ignore_ascii_case(keep))
        .map(|copy| copy.file.as_str())
        .collect();
    match copies.as_slice() {
        [file] => Ok(file.to_string()),
        [] => Err(Error::NotFound(format!("conflict copy {keep:?}"))),
        files => Err(Error::InvalidArgument(format!(
            "device {keep:?} has several copies, pass a file name:\n  {}",
            files.join("\n  ")
        ))),
    }
}

const DAYS: [(&str, Day); 7] = [
    ("mon", Day::Mon),
    ("tue", Day::Tue),
    ("wed", Day::Wed),
    ("thu", Day::Thu),
    ("fri", Day::Fri),
    ("sat", Day::Sat),
    ("sun", Day::Sun),
];

fn day_index(name: &str) -> Result<usize> {
    DAYS.iter()
        .position(|(day, _)| *day == name)
        .ok_or_else(|| Error::InvalidArgument(format!("unknown day {name:?}, expected mon … sun")))
}

fn active_days(spec: &str) -> Result<Option<Vec<Day>>> {
    if spec == "daily" {
        return Ok(None);
    }
    let mut days = Vec::new();
    for part in spec.split(',') {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let (first, last) = (day_index(first)?, day_index(last)?);
        let count = (last + DAYS.len() - first) % DAYS.len() + 1;
        days.extend((first..first + count).map(|index| DAYS[index % DAYS.len()].1));
    }
    Ok(Some(days))
}

fn mute_schedule(schedule: &[String]) -> Result<(Option<Vec<Day>>, Option<String>)> {
    if schedule == ["none"] {
        return Ok((None, None));
    }
    let mut days = None;
    let mut hours = None;
    for part in schedule {
        if part.contains(':') {
            hours = Some(part.clone());
        } else {
            days = active_days(part)?;
        }
    }
    Ok((days, hours))
}

fn io_error(path: PathBuf) -> impl FnOnce(io::Error) -> Error {
    move |source| Error::Io { path, source }
}

fn edit_in_editor(initial: &str) -> Result<String> {
    let path = std::env::temp_dir().join(format!("memo-{}.md", std::process::id()));
    fs::write(&path, initial).map_err(io_error(path.clone()))?;
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".to_string());
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(&path)
        .status();
    let text = fs::read_to_string(&path).map_err(io_error(path.clone()));
    let _ = fs::remove_file(&path);
    match status {
        Ok(status) if status.success() => text,
        _ => Err(Error::InvalidArgument(
            "the editor failed, nothing was saved".to_string(),
        )),
    }
}

fn note_body(text: Vec<String>) -> Result<String> {
    let body = if !text.is_empty() {
        text.join(" ")
    } else if !io::stdin().is_terminal() {
        let mut body = String::new();
        io::stdin()
            .read_to_string(&mut body)
            .map_err(io_error(PathBuf::from("stdin")))?;
        body
    } else {
        edit_in_editor("")?
    };
    if body.trim().is_empty() {
        return Err(Error::InvalidArgument(
            "the note is empty, nothing was saved".to_string(),
        ));
    }
    Ok(body)
}

fn run(store: &Store, command: Command) -> Result<(Response, String)> {
    let todo_done = |response: Response, verb: &str| -> (Response, String) {
        let line = render::todo_line(&expect!(&response, Response::Todo).row);
        (response, format!("{verb}{line}\n"))
    };
    let note_done = |response: Response, verb: &str| -> (Response, String) {
        let line = render::note_line(&expect!(&response, Response::Note).row);
        (response, format!("{verb}{line}\n"))
    };
    let todos = |response: Response| -> (Response, String) {
        let text = render::todo_list(expect!(&response, Response::Todos), false);
        (response, text)
    };
    let workspaces = |response: Response| -> (Response, String) {
        let text = render::workspaces(expect!(&response, Response::Workspaces));
        (response, text)
    };
    Ok(match command {
        Command::Workspaces => workspaces(store.handle(Request::Workspaces)?),
        Command::Workspace(WorkspaceCommand::Add { name }) => {
            workspaces(store.handle(Request::CreateWorkspace { name })?)
        }
        Command::Workspace(WorkspaceCommand::Rename { name, new_name }) => {
            workspaces(store.handle(Request::RenameWorkspace { name, new_name })?)
        }
        Command::Workspace(WorkspaceCommand::Rm { name, force }) => {
            workspaces(store.handle(Request::DeleteWorkspace { name, force })?)
        }
        Command::Todos { workspace, all } => {
            let response = store.handle(Request::Todos { workspace })?;
            let text = render::todo_list(expect!(&response, Response::Todos), all);
            (response, text)
        }
        Command::Add {
            workspace,
            text,
            due,
            priority,
            details,
        } => {
            let request = Request::AddTodo {
                workspace,
                text: text.join(" "),
                details: details.unwrap_or_default(),
                due,
                priority: priority.map(Priority::from).unwrap_or_default(),
            };
            todo_done(store.handle(request)?, "added ")
        }
        Command::Done { workspace, todo } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            todo_done(store.handle(Request::Complete { workspace, id })?, "")
        }
        Command::Reopen { workspace, todo } => {
            let id = find_todo(store, &workspace, &todo, Todos::Done)?;
            todo_done(store.handle(Request::Reopen { workspace, id })?, "")
        }
        Command::Edit {
            workspace,
            todo,
            text,
            details,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::All)?;
            let request = Request::EditTodo {
                workspace,
                id,
                text,
                details,
            };
            todo_done(store.handle(request)?, "")
        }
        Command::Due {
            workspace,
            todo,
            due,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            let due = (due != "none").then_some(due);
            todo_done(store.handle(Request::SetDue { workspace, id, due })?, "")
        }
        Command::Priority {
            workspace,
            todo,
            priority,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            let request = Request::SetPriority {
                workspace,
                id,
                priority: priority.into(),
            };
            todo_done(store.handle(request)?, "")
        }
        Command::Snooze {
            workspace,
            todo,
            until,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            todo_done(
                store.handle(Request::Snooze {
                    workspace,
                    id,
                    until,
                })?,
                "",
            )
        }
        Command::ShowFrom {
            workspace,
            todo,
            show_from,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            let show_from = (show_from != "none").then_some(show_from);
            let request = Request::SetShowFrom {
                workspace,
                id,
                show_from,
            };
            todo_done(store.handle(request)?, "")
        }
        Command::Move {
            workspace,
            todo,
            position,
        } => {
            let id = find_todo(store, &workspace, &todo, Todos::Open)?;
            todos(store.handle(Request::MoveTodo {
                workspace,
                id,
                position: position - 1,
            })?)
        }
        Command::Sort { workspace, sort } => todos(store.handle(Request::SetSort {
            workspace,
            sort: sort.into(),
        })?),
        Command::Mute { workspace, until } => {
            workspaces(store.handle(Request::Mute { workspace, until })?)
        }
        Command::Unmute { workspace } => workspaces(store.handle(Request::Unmute { workspace })?),
        Command::ActiveHours {
            workspace,
            schedule,
        } => {
            let (days, hours) = mute_schedule(&schedule)?;
            workspaces(store.handle(Request::SetMuteSchedule {
                workspace,
                days,
                hours,
            })?)
        }
        Command::Rm { workspace, todo } => {
            let list = todo_list(store, &workspace)?;
            let rows: Vec<TodoRow> = list
                .open
                .into_iter()
                .chain(list.later)
                .chain(list.done)
                .collect();
            let row = pick(&todo, "todo", &rows, |row| &row.id, |row| &row.text)?;
            let response = store.handle(Request::Delete {
                workspace,
                kind: Kind::Todo,
                id: row.id.clone(),
            })?;
            (response, format!("deleted {}\n", render::todo_line(row)))
        }
        Command::Notes { workspace } => {
            let response = store.handle(Request::Notes { workspace })?;
            let text = render::note_list(expect!(&response, Response::Notes));
            (response, text)
        }
        Command::Note(NoteCommand::Show { workspace, note }) => {
            let id = find_note(store, &workspace, &note)?;
            let detail = load_note(store, &workspace, id)?;
            let text = render::note_full(&detail);
            (Response::Note(Box::new(detail)), text)
        }
        Command::Note(NoteCommand::Add { workspace, text }) => {
            let body = note_body(text)?;
            note_done(
                store.handle(Request::AddNote {
                    workspace,
                    body,
                    folder: None,
                })?,
                "added ",
            )
        }
        Command::Note(NoteCommand::Edit { workspace, note }) => {
            let id = find_note(store, &workspace, &note)?;
            let detail = load_note(store, &workspace, id.clone())?;
            let body = edit_in_editor(&detail.body)?;
            if body == detail.body {
                let line = render::note_line(&detail.row);
                (
                    Response::Note(Box::new(detail)),
                    format!("unchanged {line}\n"),
                )
            } else {
                note_done(
                    store.handle(Request::EditNote {
                        workspace,
                        id,
                        body,
                        base: None,
                    })?,
                    "",
                )
            }
        }
        Command::Note(NoteCommand::Check {
            workspace,
            note,
            item,
            off,
        }) => {
            let id = find_note(store, &workspace, &note)?;
            let detail = load_note(store, &workspace, id.clone())?;
            let index = find_check(&detail, &item)?;
            let response = store.handle(Request::SetCheck {
                workspace,
                kind: Kind::Note,
                id,
                index,
                checked: !off,
            })?;
            let text = render::note_full(expect!(&response, Response::Note));
            (response, text)
        }
        Command::Note(NoteCommand::Rm { workspace, note }) => {
            let id = find_note(store, &workspace, &note)?;
            let detail = load_note(store, &workspace, id.clone())?;
            let response = store.handle(Request::Delete {
                workspace,
                kind: Kind::Note,
                id,
            })?;
            (
                response,
                format!("deleted {}\n", render::note_line(&detail.row)),
            )
        }
        Command::Search { query, workspace } => {
            let response = store.handle(Request::Search {
                query: query.join(" "),
                workspace,
                limit: None,
            })?;
            let highlight = io::stdout().is_terminal();
            let text = render::search(expect!(&response, Response::Search), highlight);
            (response, text)
        }
        Command::Reminders => {
            let response = store.handle(Request::Reminders)?;
            let text = render::reminders(expect!(&response, Response::Reminders));
            (response, text)
        }
        Command::ReminderTime { time } => {
            let request = match time {
                Some(time) => Request::SetReminderTime { time },
                None => Request::Settings,
            };
            let response = store.handle(request)?;
            let text = render::settings(expect!(&response, Response::Settings));
            (response, text)
        }
        Command::Conflicts { workspace } => {
            let response = store.handle(Request::Conflicts { workspace })?;
            let text = render::conflicts(expect!(&response, Response::Conflicts));
            (response, text)
        }
        Command::Resolve {
            workspace,
            item,
            keep,
        } => {
            let request = Request::Conflicts {
                workspace: workspace.clone(),
            };
            let list = expect!(store.handle(request)?, Response::Conflicts);
            let conflict = find_conflict(&list.conflicts, &item)?;
            let response = store.handle(Request::ResolveConflict {
                workspace,
                kind: conflict.kind,
                id: conflict.id.clone(),
                keep: keep_choice(conflict, &keep)?,
            })?;
            let text = render::conflicts(expect!(&response, Response::Conflicts));
            (response, text)
        }
        Command::Json { .. } | Command::Watch | Command::Formulas { .. } => {
            unreachable!("handled before run")
        }
    })
}

fn default_data_dir() -> Option<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(data_home.join("memo"))
}

fn cache_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .map(|cache| cache.join("memo/formulas"))
}

#[derive(Serialize)]
struct FormulaFile {
    path: PathBuf,
    width: f32,
    height: f32,
    baseline: f32,
}

fn formulas(size: f32, scale: f32, color: &str, latex: &[String]) -> ExitCode {
    let Some(dir) = cache_dir() else {
        eprintln!("memo: no cache folder, set HOME");
        return ExitCode::from(2);
    };
    if let Err(error) = fs::create_dir_all(&dir) {
        eprintln!("memo: {}: {error}", dir.display());
        return ExitCode::FAILURE;
    }
    let mut files = Vec::with_capacity(latex.len());
    for source in latex {
        let Some(formula) = memo_core::math::render(source, size, scale, color) else {
            files.push(None);
            continue;
        };
        let mut hasher = DefaultHasher::new();
        (source, size.to_bits(), scale.to_bits(), color).hash(&mut hasher);
        let path = dir.join(format!("{:016x}.png", hasher.finish()));
        if !path.exists()
            && let Err(error) = fs::write(&path, &formula.png)
        {
            eprintln!("memo: {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        files.push(Some(FormulaFile {
            path,
            width: formula.width,
            height: formula.height,
            baseline: formula.baseline,
        }));
    }
    if print_line(&files).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn print_line(value: &impl Serialize) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    writeln!(out)?;
    out.flush()
}

fn fail(error: &Error, json: bool) -> ExitCode {
    if json {
        let _ = print_line(&ErrorReply::from(error));
    } else {
        eprintln!("memo: {error}");
    }
    ExitCode::FAILURE
}

fn json(store: &Store, request: Option<String>) -> ExitCode {
    if let Some(request) = request {
        let reply = store.handle_json(&request);
        if print_line(&reply).is_err() || matches!(reply, Reply::Error(_)) {
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else {
            return ExitCode::FAILURE;
        };
        if line.trim().is_empty() {
            continue;
        }
        if print_line(&store.handle_json(&line)).is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn watch(store: &Store) -> ExitCode {
    let watching = store.watch(|changes| {
        let printed = match changes {
            Ok(changes) => print_line(&changes),
            Err(error) => print_line(&ErrorReply::from(&error)),
        };
        if printed.is_err() {
            std::process::exit(0);
        }
    });
    let _watch = match watching {
        Ok(watch) => watch,
        Err(error) => return fail(&error, true),
    };
    loop {
        std::thread::park();
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Formulas {
        size,
        scale,
        color,
        latex,
    } = &cli.command
    {
        return formulas(*size, *scale, color, latex);
    }
    let Some(data) = cli.data.or_else(default_data_dir) else {
        eprintln!("memo: no data folder, pass --data or set HOME");
        return ExitCode::from(2);
    };
    let store = match Store::open(&data, Box::new(SystemEnvironment)) {
        Ok(store) => store,
        Err(error) => return fail(&error, cli.json),
    };
    match cli.command {
        Command::Json { request } => json(&store, request),
        Command::Watch => watch(&store),
        command => match run(&store, command) {
            Ok((response, text)) => {
                if cli.json {
                    let _ = print_line(&Reply::Ok(response));
                } else {
                    print!("{text}");
                }
                ExitCode::SUCCESS
            }
            Err(error) => fail(&error, cli.json),
        },
    }
}
