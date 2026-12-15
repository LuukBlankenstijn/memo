use memo_core::views::{
    ConflictList, NoteDetail, NoteList, NoteRow, Reminder, Reminders, Settings, Sort, TodoList,
    TodoRow, WorkspaceList,
};
use memo_core::{DueStatus, Kind, Priority, SearchResults, Segment};

use crate::resolve::short_id;

const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

fn priority_name(priority: Priority) -> &'static str {
    match priority {
        Priority::Low => "low",
        Priority::Medium => "medium",
        Priority::High => "high",
    }
}

fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::Priority => "priority",
        Sort::Due => "due",
        Sort::Manual => "manual",
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Todo => "todo",
        Kind::Note => "note",
    }
}

fn with_details(line: String, parts: &[String]) -> String {
    if parts.is_empty() {
        line
    } else {
        format!("{line}  · {}", parts.join(" · "))
    }
}

fn plural(count: usize, word: &str) -> String {
    let suffix = if count == 1 { "" } else { "s" };
    format!("{count} {word}{suffix}")
}

pub fn todo_line(row: &TodoRow) -> String {
    let mut parts = Vec::new();
    parts.push(priority_name(row.priority).to_string());
    if let Some(due) = &row.due {
        parts.push(match due.status {
            Some(DueStatus::Overdue) => format!("{} (overdue)", due.label),
            _ => due.label.clone(),
        });
    }
    if let Some(snoozed) = &row.snoozed_until {
        parts.push(format!("snoozed until {}", snoozed.label));
    }
    if let Some(show_from) = &row.show_from {
        parts.push(match &show_from.from {
            Some(from) => format!("shows from {}", from.label),
            None => format!("shows {}", show_from.label),
        });
    }
    if row.has_details {
        parts.push("details".to_string());
    }
    if row.conflict {
        parts.push("conflict".to_string());
    }
    let check = if row.done { "☑" } else { "☐" };
    with_details(
        format!("{check} {:<6}  {}", short_id(&row.id), row.text),
        &parts,
    )
}

pub fn todo_list(list: &TodoList, all: bool) -> String {
    let counts = &list.counts;
    let mut header = vec![
        format!("sort {}", sort_name(list.sort)),
        format!("{} open", counts.open),
    ];
    if counts.overdue > 0 {
        header.push(format!("{} overdue", counts.overdue));
    }
    if counts.due_today > 0 {
        header.push(format!("{} due today", counts.due_today));
    }
    if !all && counts.later > 0 {
        header.push(format!("{} later (--all)", counts.later));
    }
    if !all && counts.done > 0 {
        header.push(format!("{} done (--all)", counts.done));
    }
    if let Some(label) = &list.mute.label {
        header.push(label.clone());
    }
    let mut out = format!("{} · {}\n", list.workspace, header.join(" · "));
    let mut rows: Vec<&TodoRow> = list.open.iter().collect();
    if all {
        rows.extend(&list.later);
        rows.extend(&list.done);
    }
    for row in rows {
        out.push_str(&todo_line(row));
        out.push('\n');
    }
    out
}

pub fn workspaces(list: &WorkspaceList) -> String {
    let width = list
        .workspaces
        .iter()
        .map(|workspace| workspace.name.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for workspace in &list.workspaces {
        let mut parts = Vec::new();
        match &workspace.mute.label {
            Some(label) => parts.push(label.clone()),
            None => {
                parts.push(format!("{} open", workspace.open));
                if workspace.overdue > 0 {
                    parts.push(format!("{} overdue", workspace.overdue));
                }
                if workspace.due_today > 0 {
                    parts.push(format!("{} due today", workspace.due_today));
                }
            }
        }
        parts.push(plural(workspace.notes as usize, "note"));
        if workspace.conflicts > 0 {
            parts.push(plural(workspace.conflicts as usize, "conflict"));
        }
        if let Some(schedule) = &workspace.mute.schedule {
            parts.push(format!("active {}", schedule.label));
        }
        out.push_str(&format!(
            "{:<width$}  {}\n",
            workspace.name,
            parts.join(" · ")
        ));
    }
    if out.is_empty() {
        out.push_str("no workspaces yet: memo workspace add <name>\n");
    }
    out
}

pub fn note_line(row: &NoteRow) -> String {
    let mut parts = Vec::new();
    if let Some(checklist) = row.checklist {
        parts.push(format!("{}/{} checked", checklist.done, checklist.total));
    }
    if let Some(updated) = &row.updated {
        parts.push(updated.label.clone());
    }
    if row.conflict {
        parts.push("conflict".to_string());
    }
    with_details(format!("{:<6}  {}", short_id(&row.id), row.title), &parts)
}

pub fn note_list(list: &NoteList) -> String {
    let mut out = format!(
        "{} · {}\n",
        list.workspace,
        plural(list.notes.len(), "note")
    );
    for row in &list.notes {
        out.push_str(&note_line(row));
        out.push('\n');
    }
    out
}

pub fn note_full(note: &NoteDetail) -> String {
    let mut out = format!("{}\n", note.plain);
    if note.row.conflict {
        out.push_str(&format!(
            "\nthis note has conflicting versions: memo conflicts {}\n",
            note.workspace
        ));
    }
    out
}

fn segments(segments: &[Segment], highlight: bool) -> String {
    segments
        .iter()
        .map(|segment| {
            if highlight && segment.highlight {
                format!("{BOLD}{}{RESET}", segment.text)
            } else {
                segment.text.clone()
            }
        })
        .collect()
}

pub fn search(results: &SearchResults, highlight: bool) -> String {
    let mut out = String::new();
    for hit in &results.results {
        let check = match (hit.kind, hit.done) {
            (Kind::Todo, true) => "☑ ",
            (Kind::Todo, false) => "☐ ",
            (Kind::Note, _) => "",
        };
        out.push_str(&format!(
            "{:<4}  {}  {:<6}  {check}{}\n",
            kind_name(hit.kind),
            hit.workspace,
            short_id(&hit.id),
            segments(&hit.title, highlight)
        ));
        if let Some(snippet) = &hit.snippet {
            out.push_str(&format!("      {}\n", segments(snippet, highlight)));
        }
    }
    if out.is_empty() {
        out.push_str("no matches\n");
    }
    out
}

fn reminder_line(reminder: &Reminder) -> String {
    format!(
        "  {}  {}  {:<6}  {}\n",
        reminder.due.label,
        reminder.workspace,
        short_id(&reminder.id),
        reminder.text
    )
}

pub fn reminders(reminders: &Reminders) -> String {
    let mut out = String::new();
    if !reminders.active.is_empty() {
        out.push_str("due now:\n");
        reminders
            .active
            .iter()
            .for_each(|reminder| out.push_str(&reminder_line(reminder)));
    }
    if !reminders.upcoming.is_empty() {
        out.push_str("upcoming:\n");
        reminders
            .upcoming
            .iter()
            .for_each(|reminder| out.push_str(&reminder_line(reminder)));
    }
    if out.is_empty() {
        out.push_str("no reminders\n");
    }
    out
}

pub fn conflicts(list: &ConflictList) -> String {
    let mut out = String::new();
    for conflict in &list.conflicts {
        let current = conflict
            .current
            .as_ref()
            .map_or("(deleted)".to_string(), |version| version.title.clone());
        out.push_str(&format!(
            "{} {:<6}  current: {current}\n",
            kind_name(conflict.kind),
            short_id(&conflict.id)
        ));
        for copy in &conflict.copies {
            let when = copy
                .conflicted_at
                .as_ref()
                .map_or(String::new(), |moment| format!(" ({})", moment.label));
            out.push_str(&format!(
                "  copy from {}{when}: {}\n",
                copy.device, copy.version.title
            ));
        }
    }
    if out.is_empty() {
        out.push_str("no conflicts\n");
    } else {
        out.push_str(&format!(
            "keep one version: memo resolve {} <item> --keep current|<device>\n",
            list.workspace
        ));
    }
    out
}

pub fn settings(settings: &Settings) -> String {
    format!("reminder time {}\n", settings.reminder_time)
}
