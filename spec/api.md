# memo core API

Version 1. Every frontend talks to the core through one request/response protocol, whatever the transport: the CLI
(JSON on stdin/stdout), UniFFI (Kotlin) and the C ABI all pass the same requests and view models. The core does the
rules; frontends render the view models they get back and send requests for every action.

The rules behind the views (due status, reminders, manual order, conflicts) are defined in [format.md](format.md).

## Protocol

A request is a JSON object with an `op` field and the op's parameters. Unknown fields are rejected.

```json
{"op": "set_due", "workspace": "work", "id": "01JF00000000000000000000T1", "due": "2026-12-09"}
```

A successful response is the view model of the op. A failed one is an error object:

```json
{"error": {"code": "not_found", "message": "workspace \"nope\" not found"}}
```

| Code | Meaning |
|---|---|
| `invalid_argument` | malformed request, invalid name, id, date or text |
| `not_found` | workspace, item, checklist item or conflict does not exist |
| `already_exists` | workspace name taken (case-insensitively) |
| `not_empty` | deleting a workspace that still has items, without `force` |
| `io` | filesystem error |
| `watch` | watching the data folder failed |

Messages are for humans and logs; frontends act on the code only.

The core keeps no state between requests: every request reads the data folder, so changes arriving through sync show
up in the next request. Frontends re-request their current view when the folder changes (see [Watching](#watching)).

### Schemas

The protocol is defined by Rust types in the core; `spec/schema/` holds the JSON Schemas (draft 2020-12) generated
from them, for typed clients in other languages:

| File | Describes |
|---|---|
| `request.schema.json` | a request (`oneOf`, discriminated by `op`) |
| `reply.schema.json` | a reply: one of the view models below, or an error object |
| `changes.schema.json` | one watch event |

The view model a request gets back is fixed per `op` (table below), so clients map ops to reply types and need not
guess from the shape. A test fails when the files are out of date with the Rust types, and the conformance runner
checks every fixture reply against `reply.schema.json`. Requests the schema rejects are always rejected by the core
with `invalid_argument`; the core also rejects some requests the schema allows (empty todo text, taken names).

### Watching

The core watches the data folder and reports changes in batches (collected for 200 ms):

```json
{"workspaces": false, "changed": ["work"]}
```

- `changed`: workspaces whose items or settings changed; refresh views of those workspaces.
- `workspaces: true`: something directly in the data folder changed (a workspace was created, renamed or deleted,
  or the global settings changed); refresh everything shown, `changed` may then be incomplete.
- Hidden files (Syncthing's and the core's temp files, `.stfolder`, `.stversions`) never cause events. A frontend's
  own writes do, which is harmless.
- Workspace counts (WorkspaceList) and reminders depend on every workspace: refresh them on any event.

## Transports

### CLI

```
memo [--data DIR] [--json] <command>
```

For frontends and scripts:

- `memo json '<request>'`: prints the reply as one JSON line; exit code 1 for an error reply.
- `memo json` without a request: reads one request per line from stdin and prints one reply line each, so a
  frontend can keep one process open.
- `memo watch`: prints one line per watch event (or an error object) until stdout closes.

For people, every op has a command that prints text, or the JSON reply with `--json` (`memo --help` lists them):

```
memo add work Call the plumber --due 2026-12-08T14:00 --priority high
memo todos work [--all]
memo done work plumber
memo note add work            # from stdin, or $VISUAL / $EDITOR
memo note check work packing charger
memo search milk
memo mute work 3h            # or tomorrow, monday, 2026-12-24, 2026-12-24T08:00, forever
memo unmute work
memo active-hours work mon-fri 08:00-18:00   # or one of the two; none removes them
```

- A todo, note, checklist item or conflicting item is named by its id, the end of its id (at least 4 characters;
  lists show the last 6), or its text. An exact id beats an id ending, which beats exact text, which beats text
  containing the reference. A reference matching several items fails and lists them; nothing is ever picked by
  list position, because positions change with the synced sort mode and with every sync.
- `done`, `due`, `priority`, `snooze`, `show-from` and `move` only consider open todos (later ones included),
  `reopen` only done ones.
- Errors go to stderr (with `--json`, as an error object on stdout) with exit code 1. The data folder defaults to
  `$XDG_DATA_HOME/memo` (`~/.local/share/memo`). Usage errors exit with code 2.

### Rust, Kotlin, C

Rust uses `Store::handle(Request) -> Result<Response>` and `Store::watch(callback)` directly; `Store::handle_json`
takes and returns the JSON protocol. UniFFI and the C ABI expose the same types (Track 5).

### Inputs

- `due`: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`; `null` clears it.
- `until` (snooze): `YYYY-MM-DDTHH:MM`.
- `show_from`: `3d`, `2w`, `1mo` (1–999 days, weeks or months before `due`) or `YYYY-MM-DD`; `null` clears it.
- `priority`: `low`, `medium` or `high`. Every todo has one; `add_todo` defaults to `medium`.
- `kind`: `todo` or `note`.
- `sort`: `priority`, `due` or `manual`.
- `time` (reminder time): `HH:MM`.
- `until` (mute): `forever`; a duration from now (`30m`, `3h`, `2d`, `1w`: 1–9999 minutes, hours, days or weeks);
  `tomorrow` or a weekday name (`monday` … `sunday`, the next one after today) at 00:00; `YYYY-MM-DD` at 00:00; or
  `YYYY-MM-DDTHH:MM`. It must lie after `now`.
- `days` (active days): a non-empty array of `mon`, `tue`, `wed`, `thu`, `fri`, `sat`, `sun`, or `null` for every
  day. `hours` (active hours): `HH:MM-HH:MM` with different times, or `null` for all day.

Settings (the workspace sort mode and mute, the reminder time) are stored in the data folder and synced, see
format.md; requests never carry them except to change them.

## Operations

| `op` | Parameters | Response |
|---|---|---|
| `workspaces` | — | WorkspaceList |
| `create_workspace` | `name` | WorkspaceList |
| `rename_workspace` | `name`, `new_name` | WorkspaceList |
| `delete_workspace` | `name`, `force` (default `false`) | WorkspaceList |
| `todos` | `workspace` | TodoList, in the workspace's sort mode |
| `set_sort` | `workspace`, `sort` | TodoList |
| `todo` | `workspace`, `id` | TodoDetail |
| `add_todo` | `workspace`, `text`, `details` (default `""`), `due`, `priority` (default `medium`) | TodoDetail |
| `edit_todo` | `workspace`, `id`, `text`, `details` (each optional, absent keeps the current value) | TodoDetail |
| `complete` / `reopen` | `workspace`, `id` | TodoDetail |
| `set_due` | `workspace`, `id`, `due` | TodoDetail |
| `set_priority` | `workspace`, `id`, `priority` | TodoDetail |
| `snooze` | `workspace`, `id`, `until` | TodoDetail |
| `set_show_from` | `workspace`, `id`, `show_from` | TodoDetail |
| `move_todo` | `workspace`, `id`, `position` (0-based index in the TodoList's `open`, i.e. among visible open todos in manual order; later todos are not counted) | TodoList |
| `notes` | `workspace` | NoteList |
| `note` | `workspace`, `id` | NoteDetail |
| `add_note` | `workspace`, `body`, `folder` (optional) | NoteDetail |
| `set_folder` | `workspace`, `id`, `folder` (`null`: out of any folder) | NoteDetail |
| `create_folder` | `workspace`, `path` (missing ancestors are created too) | NoteList |
| `rename_folder` | `workspace`, `path`, `new_path` (may move it under another folder) | NoteList |
| `delete_folder` | `workspace`, `path` (its notes move to its parent) | NoteList |
| `edit_note` | `workspace`, `id`, `body`, `base` (optional: the body the edit started from) | NoteDetail |
| `set_check` | `workspace`, `kind`, `id`, `index`, `checked` | TodoDetail or NoteDetail |
| `delete` | `workspace`, `kind`, `id` | `{"ok": true}` |
| `move_to_workspace` | `workspace`, `kind`, `id`, `to` | TodoDetail or NoteDetail in the target workspace |
| `conflicts` | `workspace` | ConflictList |
| `resolve_conflict` | `workspace`, `kind`, `id`, `keep` (`"current"` or a copy's `file`) | ConflictList |
| `search` | `query`, `workspace` (absent: all workspaces), `limit` (default 50) | SearchResults |
| `reminders` | — | Reminders |
| `settings` | — | Settings |
| `set_reminder_time` | `time` | Settings |
| `mute` | `workspace`, `until` | WorkspaceList |
| `unmute` | `workspace` | WorkspaceList |
| `set_mute_schedule` | `workspace`, `days`, `hours` (both `null`: no schedule) | WorkspaceList |

Notes:

- `add_todo` and `edit_todo` take the todo text as one non-empty line; surrounding whitespace is trimmed.
- `set_due` also clears `snoozed_until`.
- `set_check` sets a checklist item to `checked` rather than toggling it, so a repeated request is harmless. On a
  todo it counts only the checklist items in its details.
- `move_todo` on a done todo is `invalid_argument`. `position` past the end moves to the end.
- `mute`, `unmute` and `set_mute_schedule` follow the rules in format.md (Muting). `mute` on a muted workspace
  replaces the end; `unmute` on a workspace that is not muted changes nothing.

## View models

Field order in the examples is the order the core emits; consumers MUST NOT depend on it. Optional values are
`null`, never absent, except `issues`, which is omitted when empty.

### Shared shapes

```jsonc
// Moment: a point in time with its display label
{"value": "2026-12-07T08:30:00Z", "label": "09:30"}

// DueView: status is null for done todos
{"value": "2026-12-07T14:00", "label": "Today 14:00", "status": "today"}

// Segment: a piece of text, highlighted where it matched a search
{"text": "milk", "highlight": true}
```

- `status`: `overdue`, `today`, `tomorrow`, `upcoming`, `later` (see format.md). Frontends map it to colour tokens.
- Labels: `Today`, `Tomorrow`, `Yesterday`, a weekday name for the next 2–6 days, otherwise `9 Dec` (this year) or
  `9 Jan 2027`; date-times append ` HH:MM`. Timestamps (`created`, `updated`) are labelled `HH:MM` when today,
  otherwise like dates, in the device's time zone.
- Actions: `complete`, `reopen`, `edit`, `delete`, `set_due`, `set_priority`, `snooze`, `set_show_from`, `move`, `move_workspace`,
  `resolve_conflict`. A frontend offers exactly the actions listed on a row.

### WorkspaceList

```json
{"workspaces": [{"name": "work", "sort": "priority", "open": 7, "overdue": 1, "due_today": 1, "notes": 3, "conflicts": 1, "mute": MuteView}],
 "next_change": "2026-12-21T08:00"}
```

`conflicts` counts items with at least one conflict copy. `open`, `overdue` and `due_today` leave out later todos,
and are 0 while the workspace is muted. `next_change` is the earliest `next_change` of all workspaces' mutes.

### MuteView

```json
{
  "muted": true,
  "until": {"value": "2026-12-21T08:00", "label": "Monday 08:00"},
  "label": "Muted until Monday 08:00",
  "next_change": "2026-12-21T08:00",
  "schedule": {"days": ["mon", "tue", "wed", "thu", "fri"], "hours": "08:00-18:00", "label": "Mon–Fri 08:00–18:00"},
  "options": [{"label": "1 hour", "until": "1h"}, {"label": "Indefinitely", "until": "forever"}]
}
```

- `muted`: muted now. `until`: when this mute ends; `null` when not muted or muted indefinitely. `label`: `Muted
  until …` (`today`/`tomorrow` in lower case) or `Muted`; `null` when not muted.
- `next_change`: when `muted` flips next, `null` if never. Nothing changes in the data folder then, so frontends
  re-request their views at that moment.
- `schedule`: the active hours, `null` without. `days` lists all active days (all seven for every day), `hours` is
  `null` for all day. `label`: consecutive days joined (`Mon–Fri`, `Sat, Sun`, `Every day`), then the hours.
- `options`: mute presets; pass `until` to `mute` as is. Their `until` is relative (`1h`, `3h`, `tomorrow`,
  `monday`, `forever`), so a preset stays right however long a view is shown. `Until Monday` is left out when
  Monday is tomorrow.

Frontends show a muted workspace dimmed with its `label` instead of counts, and leave it out of badges.

### TodoList

```json
{
  "workspace": "work",
  "sort": "priority",
  "open": [TodoRow],
  "later": [TodoRow],
  "done": [TodoRow],
  "counts": {"open": 7, "later": 1, "done": 2, "overdue": 1, "due_today": 1, "badge": 2},
  "mute": MuteView
}
```

- `sort` is the workspace's sort mode; `open` holds the open todos that are not later (see format.md, Showing
  later) and is sorted by it:
  - `priority`: high → low, then due moment (no due last);
  - `due`: due moment (no due last), then priority;
  - `manual`: rank (unranked last);
  - all three then by `created` (missing last), then id.
- `later` holds the later todos, sorted by show date, then like `open`. Frontends show it collapsed below `open`
  ("2 later · next 17 Dec") and SHOULD NOT count it in badges or widgets; `counts.open` leaves it out.
- `done` is sorted by `updated`, newest first.
- `badge` is `overdue + due_today`, or `null` when that is 0 or the workspace is muted.

### TodoRow

```json
{
  "id": "01JF00000000000000000000T2",
  "text": "Pay rent",
  "done": false,
  "priority": "medium",
  "due": {"value": "2026-12-05", "label": "5 Dec", "status": "overdue"},
  "snoozed_until": {"value": "2026-12-07T12:00", "label": "Today 12:00"},
  "show_from": {"value": "3w", "label": "3 weeks before due", "from": {"value": "2026-12-17", "label": "17 Dec"}},
  "has_details": false,
  "conflict": false,
  "issues": ["invalid priority \"urgent\""],
  "actions": ["complete", "edit", "delete", "set_due", "set_priority", "snooze", "set_show_from", "move_workspace"]
}
```

- `snoozed_until` is only set while the snooze is active.
- `show_from` is set whenever the file has a valid `show_from`. `label` reads `3 weeks before due` for a lead and
  is a date label for a date; `from` is the show date (`value` `YYYY-MM-DD`), `null` for a lead without `due`.
- Actions of an open todo: `complete`, `edit`, `delete`, `set_due`, `set_priority`, `snooze` (only with a due date),
  `set_show_from`, `move` (only in a `manual` list), `move_workspace`. Of a done todo: `reopen`, `edit`, `delete`,
  `move_workspace`. `resolve_conflict` is added when the todo has conflict copies.

### TodoDetail

A TodoRow plus:

```json
{
  "workspace": "work",
  "details": "Ask about the **boiler** as well.",
  "details_blocks": [Block],
  "created": Moment,
  "updated": Moment,
  "snooze_options": [{"label": "In 1 hour", "until": "2026-12-07T11:00"}],
  "show_from_options": [{"value": "1w", "label": "1 week before due"}]
}
```

`snooze_options` is empty for done todos and todos without a due date. Otherwise: `In 1 hour`; `This evening`
(18:00, only while that is more than an hour away); `Tomorrow` at `reminder_time`; `Next week` (next Monday at
`reminder_time`, left out when that is tomorrow).

`show_from_options` are the lead presets `1w`, `2w`, `3w`, `1mo`; empty for done todos and todos without a due
date. Frontends add a date picker for an absolute `show_from` and a way to clear it.

### NoteList, NoteRow, NoteDetail

```json
{"workspace": "work", "folders": [Folder], "notes": [NoteRow]}
```

Notes are sorted by `updated`, newest first. Folders come in display order, a parent before its children:

```json
{"path": "Uni/Verification", "name": "Verification", "depth": 1, "notes": 3}
```

`depth` is 0 for a top-level folder; `notes` counts the notes directly in the folder.

```json
{
  "id": "01JF00000000000000000000N1",
  "title": "Shopping list",
  "excerpt": "For the weekend. ☐ milk ☑ bread ☐ cheese",
  "folder": "Uni/Verification",
  "updated": Moment,
  "checklist": {"done": 1, "total": 3},
  "conflict": false,
  "actions": ["edit", "delete", "move_workspace"]
}
```

- `excerpt`: plain text of the note without its title block, whitespace collapsed, at most 140 characters (`…`
  appended when cut).
- `checklist` is `null` when the note has no checklist items.

A NoteDetail is a NoteRow plus `workspace`, `body` (the Markdown source), `blocks` ([Block]), `plain` (plain-text
rendering, for widgets) and `created`.

### Block and Inline

The fixed Markdown structure every frontend renders. Anything else in the source (tables, HTML) arrives as text.

| Block `type` | Fields |
|---|---|
| `heading` | `level` (1–6), `content` [Inline] |
| `paragraph` | `content` [Inline] |
| `list` | `ordered`, `start` (number or `null`), `items`: [{`check`: `null` or {`index`, `checked`}, `blocks`: [Block]}] |
| `code` | `lang` (or `null`), `text` |
| `quote` | `blocks` [Block] |
| `rule` | — |
| `math` | `text` (LaTeX): a ` ```math ` fence, or a paragraph that is only one `$$…$$` |

| Inline `type` | Fields |
|---|---|
| `text` | `text` |
| `emphasis`, `strong`, `strikethrough` | `content` [Inline] |
| `code` | `text` |
| `link` | `url`, `content` [Inline] (images become links with their alt text) |
| `break` | — (hard line break) |
| `math` | `text` (LaTeX): `$…$`, or `$$…$$` inside other text |

`check.index` is the checklist index to pass to `set_check`, in a note's `blocks` or a todo's `details_blocks`.

`$` opens inline math only when followed by a non-space and closes only after one, so `$5 and $6` stays text
(`$5-$6` does not: it is the formula `5-` followed by `6`).

Plain text: one line per paragraph or heading; list items prefixed `• `, `1. `, `☐ ` or `☑ `, nested items
indented; code as is; rules as `———`; math as its source between `$` (inline) or `$$` (block).

Formulas are typeset with RaTeX in the frontend: Android calls `render_formula(latex, font_size, scale, color)`
in the bindings; the CLI command `memo formulas --size N --scale N --color '#RRGGBB' LATEX…` writes PNGs to
`$XDG_CACHE_HOME/memo/formulas` and prints `[{"path", "width", "height", "baseline"} or null]`, one per formula,
in logical pixels (`baseline` from the top). `null` means the LaTeX does not parse; show its source instead.

### ConflictList

```json
{
  "workspace": "work",
  "conflicts": [{
    "kind": "todo",
    "id": "01JF00000000000000000000T3",
    "current": Version,
    "copies": [{"file": "01JF…T3.sync-conflict-20261206-120000-ABCDEF7.md", "device": "ABCDEF7",
                "conflicted_at": Moment, …Version}]
  }]
}
```

Version: `title` (todo text or note title), `body`, `done` (`null` for notes), `due` (DueView), `priority` (`null` for notes),
`updated`. `current` is `null` for an orphaned copy.

### SearchResults

```json
{
  "query": "milk",
  "results": [{
    "kind": "todo", "workspace": "work", "id": "…", "done": false,
    "matched": "title",
    "title": [{"text": "Buy ", "highlight": false}, {"text": "milk", "highlight": true}],
    "snippet": null
  }]
}
```

- Titles (todo text, note title) are matched fuzzily (fzf syntax and scoring, smart case). Title hits come first,
  best score first.
- Note bodies and todo details are matched on whole words: every word of the query must occur. Body hits follow the
  title hits, most occurrences first; their `snippet` is the first matching line, cut to 120 characters around the
  first match.
- Ties: most recently updated first, then id. An empty query returns no results.

### Reminders

```json
{
  "active": [Reminder],
  "upcoming": [Reminder],
  "next": "2026-12-07T12:00"
}
```

```json
{
  "key": "01JF00000000000000000000P1@2026-12-07T09:00",
  "workspace": "personal",
  "id": "01JF00000000000000000000P1",
  "text": "Water the plants",
  "at": "2026-12-07T09:00",
  "due": DueView,
  "snooze_options": [SnoozeOption]
}
```

- `active`: reminders whose moment has passed; show a notification for each (keyed by `key`) and withdraw shown
  notifications whose key is no longer active. `snooze_options` is filled for active reminders only, for
  notification actions.
- `upcoming`: future reminders, soonest first.
- `next`: when to request reminders again, for scheduling a wake-up: the first upcoming reminder or the next mute
  change of any workspace, whichever comes first.
- Reminders of muted workspaces are left out as described in format.md (Muting).

### Settings

```json
{"reminder_time": "09:00"}
```

The workspace sort mode is not part of Settings: it is the `sort` field of WorkspaceList entries and TodoList.

## Conformance fixtures

`spec/fixtures/<name>/` holds one fixture:

- `data/`: a data folder.
- `fixture.json`:

  ```jsonc
  {
    "description": "…",
    "now": "2026-12-07T10:00:00+01:00[+01:00]",   // RFC 9557, the device's local time and zone
    "ids": ["01JF00000000000000000000T9"],          // ids handed out to created items, in order
    "steps": [{
      "now": "…",                                   // optional, changes the clock from this step on
      "request": {"op": "…"},
      "response": {…},
      "files": {"work/todo/X.md": "…file content…", "work/todo/Y.md": null}   // optional
    }]
  }
  ```

An implementation passes a fixture when, running the steps in order against a copy of `data/`, every response equals
`response` (JSON equality; for errors only `code` is compared) and every listed file has exactly the given content
(`null`: the file does not exist).

The Rust core runs all fixtures in `core/tests/conformance.rs`; `MEMO_BLESS=1 cargo test` rewrites expectations from
the current output, to be reviewed before committing.
