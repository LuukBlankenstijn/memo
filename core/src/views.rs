use std::cmp::{Ordering, Reverse};

use jiff::ZonedDateTime;
use jiff::civil::{DateTime, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::calendar::{self, DueStatus, SnoozeOption};
use crate::folders;
use crate::item::{Item, Kind, LeadUnit, Priority, ShowFrom, format_local, format_timestamp};
use crate::markdown::{self, Block, Checklist};
use crate::mute::{self, Day, Mute};
use crate::store::{ConflictCopy, Loaded};

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Priority,
    Due,
    Manual,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Complete,
    Reopen,
    Edit,
    Delete,
    SetDue,
    SetPriority,
    Snooze,
    SetShowFrom,
    Move,
    MoveWorkspace,
    ResolveConflict,
}

pub struct Context<'a> {
    pub now: &'a ZonedDateTime,
    pub local: DateTime,
    pub reminder_time: Time,
}

impl<'a> Context<'a> {
    pub fn new(now: &'a ZonedDateTime, reminder_time: Time) -> Context<'a> {
        Context {
            now,
            local: now.datetime(),
            reminder_time,
        }
    }
}

pub fn compare(sort: Sort, a: &Item, b: &Item, reminder_time: Time) -> Ordering {
    let priority = |item: &Item| Reverse(item.priority.unwrap_or_default());
    let due = |item: &Item| {
        (
            item.due.is_none(),
            item.due.map(|due| due.moment(reminder_time)),
        )
    };
    let created = |item: &Item| (item.created.is_none(), item.created);
    fn order(item: &Item) -> (bool, Option<&str>) {
        (item.order.is_none(), item.order.as_deref())
    }
    let primary = match sort {
        Sort::Priority => priority(a)
            .cmp(&priority(b))
            .then_with(|| due(a).cmp(&due(b))),
        Sort::Due => due(a)
            .cmp(&due(b))
            .then_with(|| priority(a).cmp(&priority(b))),
        Sort::Manual => order(a).cmp(&order(b)),
    };
    primary
        .then_with(|| created(a).cmp(&created(b)))
        .then_with(|| a.id.cmp(&b.id))
}

fn recently_updated_first(a: &Item, b: &Item) -> Ordering {
    b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id))
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Moment {
    pub value: String,
    pub label: String,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct DueView {
    pub value: String,
    pub label: String,
    pub status: Option<DueStatus>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ShowFromView {
    pub value: String,
    pub label: String,
    pub from: Option<Moment>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ShowFromOption {
    pub value: String,
    pub label: String,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct WorkspaceList {
    pub workspaces: Vec<WorkspaceSummary>,
    pub next_change: Option<String>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MuteView {
    pub muted: bool,
    pub until: Option<Moment>,
    pub label: Option<String>,
    pub next_change: Option<String>,
    pub schedule: Option<ScheduleView>,
    pub options: Vec<MuteOption>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ScheduleView {
    pub days: Vec<Day>,
    pub hours: Option<String>,
    pub label: String,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct MuteOption {
    pub label: String,
    pub until: String,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct WorkspaceSummary {
    pub name: String,
    pub sort: Sort,
    pub open: u32,
    pub overdue: u32,
    pub due_today: u32,
    pub notes: u32,
    pub conflicts: u32,
    pub mute: MuteView,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TodoList {
    pub workspace: String,
    pub sort: Sort,
    pub open: Vec<TodoRow>,
    pub later: Vec<TodoRow>,
    pub done: Vec<TodoRow>,
    pub counts: TodoCounts,
    pub mute: MuteView,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
pub struct TodoCounts {
    pub open: u32,
    pub later: u32,
    pub done: u32,
    pub overdue: u32,
    pub due_today: u32,
    pub badge: Option<u32>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TodoRow {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub priority: Priority,
    pub due: Option<DueView>,
    pub snoozed_until: Option<Moment>,
    pub show_from: Option<ShowFromView>,
    pub has_details: bool,
    pub conflict: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<String>,
    pub actions: Vec<Action>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TodoDetail {
    pub workspace: String,
    #[serde(flatten)]
    pub row: TodoRow,
    pub details: String,
    pub details_blocks: Vec<Block>,
    pub created: Option<Moment>,
    pub updated: Option<Moment>,
    pub snooze_options: Vec<SnoozeOption>,
    pub show_from_options: Vec<ShowFromOption>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct NoteList {
    pub workspace: String,
    pub folders: Vec<FolderView>,
    pub notes: Vec<NoteRow>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FolderView {
    pub path: String,
    pub name: String,
    pub depth: u32,
    pub notes: u32,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct NoteRow {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub folder: Option<String>,
    pub updated: Option<Moment>,
    pub checklist: Option<Checklist>,
    pub conflict: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<String>,
    pub actions: Vec<Action>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct NoteDetail {
    pub workspace: String,
    #[serde(flatten)]
    pub row: NoteRow,
    pub body: String,
    pub blocks: Vec<Block>,
    pub plain: String,
    pub created: Option<Moment>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ConflictList {
    pub workspace: String,
    pub conflicts: Vec<ConflictView>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ConflictView {
    pub kind: Kind,
    pub id: String,
    pub current: Option<Version>,
    pub copies: Vec<CopyView>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CopyView {
    pub file: String,
    pub device: String,
    pub conflicted_at: Option<Moment>,
    #[serde(flatten)]
    pub version: Version,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Version {
    pub title: String,
    pub body: String,
    pub done: Option<bool>,
    pub due: Option<DueView>,
    pub priority: Option<Priority>,
    pub updated: Option<Moment>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Settings {
    pub reminder_time: String,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Deleted {
    pub ok: bool,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Reminders {
    pub active: Vec<Reminder>,
    pub upcoming: Vec<Reminder>,
    pub next: Option<String>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Reminder {
    pub key: String,
    pub workspace: String,
    pub id: String,
    pub text: String,
    pub at: String,
    pub due: DueView,
    pub snooze_options: Vec<SnoozeOption>,
}

fn moment(datetime: DateTime, context: &Context) -> Moment {
    Moment {
        value: format_local(datetime),
        label: calendar::local_label(datetime, context.local.date()),
    }
}

fn timestamp_moment(timestamp: Option<jiff::Timestamp>, context: &Context) -> Option<Moment> {
    timestamp.map(|timestamp| Moment {
        value: format_timestamp(timestamp),
        label: calendar::timestamp_label(timestamp, context.now),
    })
}

fn due_view(item: &Item, context: &Context) -> Option<DueView> {
    item.due.map(|due| DueView {
        value: due.to_string(),
        label: calendar::due_label(due, context.local.date()),
        status: (!item.done).then(|| calendar::due_status(due, context.local)),
    })
}

fn is_snoozed(item: &Item, context: &Context) -> bool {
    !item.done
        && item
            .snoozed_until
            .is_some_and(|until| until > context.local)
}

pub fn is_later(item: &Item, context: &Context) -> bool {
    !item.done
        && item
            .shown_from()
            .is_some_and(|from| from > context.local.date())
}

fn lead_label(amount: u16, unit: LeadUnit) -> String {
    let unit = match (unit, amount) {
        (LeadUnit::Days, 1) => "day",
        (LeadUnit::Days, _) => "days",
        (LeadUnit::Weeks, 1) => "week",
        (LeadUnit::Weeks, _) => "weeks",
        (LeadUnit::Months, 1) => "month",
        (LeadUnit::Months, _) => "months",
    };
    format!("{amount} {unit} before due")
}

fn show_from_view(item: &Item, context: &Context) -> Option<ShowFromView> {
    let show_from = item.show_from?;
    let today = context.local.date();
    let label = match show_from {
        ShowFrom::Before(amount, unit) => lead_label(amount, unit),
        ShowFrom::On(date) => calendar::date_label(date, today),
    };
    Some(ShowFromView {
        value: show_from.to_string(),
        label,
        from: item.shown_from().map(|date| Moment {
            value: date.to_string(),
            label: calendar::date_label(date, today),
        }),
    })
}

const SHOW_FROM_PRESETS: [(u16, LeadUnit); 4] = [
    (1, LeadUnit::Weeks),
    (2, LeadUnit::Weeks),
    (3, LeadUnit::Weeks),
    (1, LeadUnit::Months),
];

pub fn todo_row(item: &Item, conflict: bool, manual: bool, context: &Context) -> TodoRow {
    let mut actions = if item.done {
        vec![
            Action::Reopen,
            Action::Edit,
            Action::Delete,
            Action::MoveWorkspace,
        ]
    } else {
        let mut open = vec![
            Action::Complete,
            Action::Edit,
            Action::Delete,
            Action::SetDue,
            Action::SetPriority,
        ];
        if item.due.is_some() {
            open.push(Action::Snooze);
        }
        open.push(Action::SetShowFrom);
        if manual {
            open.push(Action::Move);
        }
        open.push(Action::MoveWorkspace);
        open
    };
    if conflict {
        actions.push(Action::ResolveConflict);
    }
    TodoRow {
        id: item.id.clone(),
        text: item.text().to_string(),
        done: item.done,
        priority: item.priority.unwrap_or_default(),
        due: due_view(item, context),
        snoozed_until: is_snoozed(item, context)
            .then(|| item.snoozed_until.map(|until| moment(until, context)))
            .flatten(),
        show_from: show_from_view(item, context),
        has_details: !item.details().is_empty(),
        conflict,
        issues: item.issues.clone(),
        actions,
    }
}

fn todo_counts(items: &[Item], context: &Context) -> TodoCounts {
    let mut counts = TodoCounts::default();
    for item in items {
        if item.done {
            counts.done += 1;
            continue;
        }
        if is_later(item, context) {
            counts.later += 1;
            continue;
        }
        counts.open += 1;
        match item.due.map(|due| calendar::due_status(due, context.local)) {
            Some(DueStatus::Overdue) => counts.overdue += 1,
            Some(DueStatus::Today) => counts.due_today += 1,
            _ => {}
        }
    }
    let urgent = counts.overdue + counts.due_today;
    counts.badge = (urgent > 0).then_some(urgent);
    counts
}

pub fn todo_list(
    workspace: &str,
    loaded: Loaded,
    sort: Sort,
    mute: &Mute,
    context: &Context,
) -> TodoList {
    let mute = mute_view(mute, context);
    let mut counts = todo_counts(&loaded.items, context);
    if mute.muted {
        counts.badge = None;
    }
    let (mut done, open): (Vec<&Item>, Vec<&Item>) =
        loaded.items.iter().partition(|item| item.done);
    let (mut later, mut open): (Vec<&Item>, Vec<&Item>) =
        open.into_iter().partition(|item| is_later(item, context));
    open.sort_by(|a, b| compare(sort, a, b, context.reminder_time));
    later.sort_by(|a, b| {
        a.shown_from()
            .cmp(&b.shown_from())
            .then_with(|| compare(sort, a, b, context.reminder_time))
    });
    done.sort_by(|a, b| recently_updated_first(a, b));
    let manual = sort == Sort::Manual;
    let rows = |items: Vec<&Item>| -> Vec<TodoRow> {
        items
            .into_iter()
            .map(|item| todo_row(item, loaded.has_conflict(&item.id), manual, context))
            .collect()
    };
    TodoList {
        workspace: workspace.to_string(),
        sort,
        open: rows(open),
        later: rows(later),
        done: rows(done),
        counts,
        mute,
    }
}

pub fn todo_detail(workspace: &str, item: &Item, conflict: bool, context: &Context) -> TodoDetail {
    let snooze_options = if item.done || item.due.is_none() {
        Vec::new()
    } else {
        calendar::snooze_options(context.local, context.reminder_time)
    };
    let show_from_options = if item.done || item.due.is_none() {
        Vec::new()
    } else {
        SHOW_FROM_PRESETS
            .iter()
            .map(|&(amount, unit)| ShowFromOption {
                value: ShowFrom::Before(amount, unit).to_string(),
                label: lead_label(amount, unit),
            })
            .collect()
    };
    TodoDetail {
        workspace: workspace.to_string(),
        row: todo_row(item, conflict, false, context),
        details: item.details().to_string(),
        details_blocks: markdown::parse(item.details()).blocks,
        created: timestamp_moment(item.created, context),
        updated: timestamp_moment(item.updated, context),
        snooze_options,
        show_from_options,
    }
}

fn note_row(
    item: &Item,
    parsed: &markdown::Markdown,
    conflict: bool,
    context: &Context,
) -> NoteRow {
    let mut actions = vec![Action::Edit, Action::Delete, Action::MoveWorkspace];
    if conflict {
        actions.push(Action::ResolveConflict);
    }
    NoteRow {
        id: item.id.clone(),
        title: parsed.title(),
        excerpt: parsed.excerpt(),
        folder: item.folder.clone(),
        updated: timestamp_moment(item.updated, context),
        checklist: (parsed.checklist.total > 0).then_some(parsed.checklist),
        conflict,
        issues: item.issues.clone(),
        actions,
    }
}

pub fn note_list(
    workspace: &str,
    loaded: Loaded,
    listed: &[String],
    context: &Context,
) -> NoteList {
    let mut items: Vec<&Item> = loaded.items.iter().collect();
    items.sort_by(|a, b| recently_updated_first(a, b));
    let folders = folders::ordered(
        listed,
        items.iter().filter_map(|item| item.folder.as_deref()),
    )
    .into_iter()
    .map(|path| FolderView {
        name: folders::name(&path).to_string(),
        depth: path.matches(folders::SEPARATOR).count() as u32,
        notes: items
            .iter()
            .filter(|item| item.folder.as_deref() == Some(path.as_str()))
            .count() as u32,
        path,
    })
    .collect();
    NoteList {
        workspace: workspace.to_string(),
        folders,
        notes: items
            .into_iter()
            .map(|item| {
                note_row(
                    item,
                    &markdown::parse(&item.body),
                    loaded.has_conflict(&item.id),
                    context,
                )
            })
            .collect(),
    }
}

pub fn note_detail(workspace: &str, item: &Item, conflict: bool, context: &Context) -> NoteDetail {
    let parsed = markdown::parse(&item.body);
    NoteDetail {
        workspace: workspace.to_string(),
        row: note_row(item, &parsed, conflict, context),
        body: item.body.clone(),
        plain: parsed.plain(),
        blocks: parsed.blocks,
        created: timestamp_moment(item.created, context),
    }
}

pub fn workspace_summary(
    name: &str,
    sort: Sort,
    todos: &Loaded,
    notes: &Loaded,
    mute: &Mute,
    context: &Context,
) -> WorkspaceSummary {
    let counts = todo_counts(&todos.items, context);
    let mute = mute_view(mute, context);
    let unless_muted = |count: u32| if mute.muted { 0 } else { count };
    WorkspaceSummary {
        name: name.to_string(),
        sort,
        open: unless_muted(counts.open),
        overdue: unless_muted(counts.overdue),
        due_today: unless_muted(counts.due_today),
        notes: count(notes.items.len()),
        conflicts: count(count_conflicted(todos) + count_conflicted(notes)),
        mute,
    }
}

pub fn mute_view(mute: &Mute, context: &Context) -> MuteView {
    let muted = mute.is_muted(context.local);
    let next_change = mute.next_change(context.local);
    let until = next_change
        .filter(|_| muted)
        .map(|until| moment(until, context));
    let label = muted.then(|| match &until {
        Some(until) => format!("Muted until {}", lowercase_relative_day(&until.label)),
        None => "Muted".to_string(),
    });
    MuteView {
        muted,
        until,
        label,
        next_change: next_change.map(format_local),
        schedule: mute.schedule.as_ref().map(|schedule| ScheduleView {
            days: schedule.days.clone(),
            hours: schedule.hours.map(mute::Hours::format),
            label: schedule.label(),
        }),
        options: mute::options(context.local.date())
            .into_iter()
            .map(|(label, until)| MuteOption {
                label: label.to_string(),
                until: until.to_string(),
            })
            .collect(),
    }
}

fn lowercase_relative_day(label: &str) -> String {
    match label.split_once(' ') {
        Some((day @ ("Today" | "Tomorrow"), time)) => format!("{} {time}", day.to_lowercase()),
        _ => label.to_string(),
    }
}

pub fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn count_conflicted(loaded: &Loaded) -> usize {
    let mut ids: Vec<&str> = loaded
        .conflicts
        .iter()
        .map(|copy| copy.item_id.as_str())
        .collect();
    ids.dedup();
    ids.len()
}

fn version(item: &Item, context: &Context) -> Version {
    let todo = item.kind == Kind::Todo;
    Version {
        title: if todo {
            item.text().to_string()
        } else {
            markdown::parse(&item.body).title()
        },
        body: item.body.clone(),
        done: todo.then_some(item.done),
        due: due_view(item, context),
        priority: todo.then(|| item.priority.unwrap_or_default()),
        updated: timestamp_moment(item.updated, context),
    }
}

pub fn conflict_list(
    workspace: &str,
    todos: Loaded,
    notes: Loaded,
    context: &Context,
) -> ConflictList {
    let mut conflicts: Vec<ConflictView> = Vec::new();
    for (kind, loaded) in [(Kind::Todo, todos), (Kind::Note, notes)] {
        for copy in &loaded.conflicts {
            let copy_view = copy_view(copy, context);
            match conflicts.last_mut() {
                Some(last) if last.kind == kind && last.id == copy.item_id => {
                    last.copies.push(copy_view)
                }
                _ => conflicts.push(ConflictView {
                    kind,
                    id: copy.item_id.clone(),
                    current: loaded
                        .items
                        .iter()
                        .find(|item| item.id == copy.item_id)
                        .map(|item| version(item, context)),
                    copies: vec![copy_view],
                }),
            }
        }
    }
    ConflictList {
        workspace: workspace.to_string(),
        conflicts,
    }
}

fn copy_view(copy: &ConflictCopy, context: &Context) -> CopyView {
    CopyView {
        file: copy.file.clone(),
        device: copy.device.clone(),
        conflicted_at: copy.when.map(|when| moment(when, context)),
        version: version(&copy.version, context),
    }
}

pub fn reminders(todos: Vec<(String, Loaded, Mute)>, context: &Context) -> Reminders {
    let mut all: Vec<(DateTime, Reminder)> = Vec::new();
    let mut next_change: Option<DateTime> = None;
    for (workspace, loaded, mute) in todos {
        next_change = next_change
            .into_iter()
            .chain(mute.next_change(context.local))
            .min();
        let muted_now = mute.is_muted(context.local);
        for item in loaded.items.iter().filter(|item| !item.done) {
            let Some(due) = item.due else { continue };
            let due_moment = due.moment(context.reminder_time);
            let at = item
                .snoozed_until
                .filter(|&until| until > due_moment)
                .unwrap_or(due_moment);
            if mute.is_muted(at) || (muted_now && at <= context.local) {
                continue;
            }
            let at_text = format_local(at);
            all.push((
                at,
                Reminder {
                    key: format!("{}@{at_text}", item.id),
                    workspace: workspace.clone(),
                    id: item.id.clone(),
                    text: item.text().to_string(),
                    at: at_text,
                    due: due_view(item, context).expect("item has a due date"),
                    snooze_options: Vec::new(),
                },
            ));
        }
    }
    all.sort_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.key.cmp(&y.key)));
    let (active, upcoming): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|(at, _)| *at <= context.local);
    let next = upcoming
        .first()
        .map(|(at, _)| *at)
        .into_iter()
        .chain(next_change)
        .min()
        .map(format_local);
    let snooze_options = calendar::snooze_options(context.local, context.reminder_time);
    Reminders {
        active: active
            .into_iter()
            .map(|(_, reminder)| Reminder {
                snooze_options: snooze_options.clone(),
                ..reminder
            })
            .collect(),
        upcoming: upcoming.into_iter().map(|(_, reminder)| reminder).collect(),
        next,
    }
}
