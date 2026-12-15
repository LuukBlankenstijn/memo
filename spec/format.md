# memo data format

Version 1. The data folder is the only interface between devices: anything that reads and writes it according to this
document interoperates with the core, whatever moves the files between devices.

Keywords MUST, SHOULD and MAY are used as in RFC 2119.

## Folder layout

```
<root>/
  README.md                      written by the core when missing, never read
  settings.md                    global settings
  work/                          workspace "work"
    settings.md                  settings of "work"
    todo/01JEXAMPLE0000000000000001.md
    todo/01JEXAMPLE0000000000000001.sync-conflict-20261207-101500-ABCDEF7.md
    notes/01JEXAMPLE0000000000000002.md
  personal/
    todo/…
    notes/…
```

- `<root>` is `$XDG_DATA_HOME/memo/` on desktop and the app's private storage on Android.
- Every direct subdirectory of `<root>` whose name does not start with `.` or `~` is a workspace; its name is the
  directory name. Files directly in `<root>` and dot-directories (`.stfolder`, `.stversions`, …) are not
  workspaces; of those files only `settings.md` is read.
- Inside a workspace only `settings.md`, `todo/` and `notes/` are read. Other files and directories are ignored and
  left alone.
- A workspace with neither `todo/` nor `notes/` is an empty workspace. Creating a workspace creates both
  subdirectories, so the empty workspace also syncs.
- Workspaces are listed in case-insensitive name order (Unicode lowercase), ties broken by the exact name.

### Workspace names

A name the core creates or renames to MUST:

- be 1 to 64 characters, with no leading or trailing whitespace;
- not start with `.` or `~`;
- not contain `/`, `\`, `:`, `*`, `?`, `"`, `<`, `>`, `|` or control characters;
- not equal another workspace's name case-insensitively (renaming a workspace to a different casing of its own name
  is allowed).

The portable character set keeps names valid on every filesystem Syncthing may sync to.

## Items

- One file per item: `<workspace>/todo/<id>.md` for todos, `<workspace>/notes/<id>.md` for notes.
- The file stem is the item's id. Ids the core creates are ULIDs in canonical form (26 characters, Crockford
  base32, upper case), so ids never collide across devices.
- Files whose name does not end in `.md`, or starts with `.` or `~`, are not items.
- Hand-made files (`groceries.md`) are items too; their id is the stem. Ids MUST NOT contain `/`, `\`, control
  characters or `.sync-conflict-`, and MUST NOT start with `.` or `~`.

### File structure

```
---
id: 01JEXAMPLE0000000000000001
done: false
due: 2026-12-09T14:00
priority: high
order: V
snoozed_until: 2026-12-09T15:00
show_from: 2w
created: 2026-12-07T09:00:00Z
updated: 2026-12-07T09:30:00Z
---
Call the plumber

Ask about the boiler as well.
```

A file starts with front matter: a line `---`, field lines, and a closing line `---`. The rest of the file is the
body, in Markdown (CommonMark plus task list items and strikethrough).

A file that does not start with a `---` line has no front matter; the whole file is the body. A file with an opening
`---` but no closing line is read the same way and reported as an issue.

### Front matter

Front matter is a restricted YAML block: one `key: value` pair per line, flat scalar values only.

Readers MUST:

- accept `\n` and `\r\n` line endings, and trailing whitespace on the `---` lines;
- accept values in double quotes (escapes `\"` and `\\`) and single quotes (`''` for a quote);
- treat an empty value, `null` and `~` as an absent field;
- keep lines they do not understand (unknown keys, comments, malformed lines) and write them back unchanged.

Writers MUST write known fields unquoted, in the order of the table below, followed by all other lines in their
original order. Absent optional fields are omitted. A known field whose value does not parse is treated as absent,
reported as an issue, and written back unchanged unless the field itself is being changed.

| Field | Items | Value | Required |
|---|---|---|---|
| `id` | all | the item id; MUST equal the file stem, the stem wins on mismatch (reported as an issue) | written always |
| `done` | todos | `true` or `false` | written always for todos; absent means `false` |
| `due` | todos | a date `YYYY-MM-DD` (all day) or a local date-time `YYYY-MM-DDTHH:MM` | no |
| `priority` | todos | `low`, `medium` or `high` | written when a todo is created or its priority set; absent or invalid means `medium` |
| `order` | todos | manual-order rank, see [Manual order](#manual-order) | no |
| `snoozed_until` | todos | local date-time `YYYY-MM-DDTHH:MM` | no |
| `show_from` | todos | a lead before `due` (`3d`, `2w`, `1mo`: 1–999 days, weeks or months) or a date `YYYY-MM-DD`; see [Showing later](#showing-later) | no |
| `folder` | notes | folder path, see [Folders](#folders); absent means the workspace itself | no |
| `created` | all | RFC 3339 timestamp, written in UTC with second precision (`2026-12-07T09:00:00Z`) | written by the core |
| `updated` | all | same format as `created` | written by the core |

- Readers MUST also accept seconds in local date-times (`2026-12-09T14:00:30`) and a space instead of `T`;
  seconds are ignored. Timestamps with any UTC offset are accepted.
- `due` and `snoozed_until` are wall-clock times without a time zone: a due time stays at 14:00 when travelling.
  `show_from` dates are local dates in the same way.
- Todo-only fields in a note are unknown fields for that note: kept, not interpreted.
- Duplicate known keys: the first occurrence counts, later ones are reported as an issue and dropped on rewrite.

### Body

**Todos.** The first non-blank line, trimmed, is the todo's text. Everything after it, with leading blank lines
removed and trailing whitespace trimmed, is the todo's details (Markdown). Writers produce `text\n` or
`text\n\ndetails\n`.

**Notes.** The body is the note. The title is the text of the first level-1 heading (`# Title` or a setext `===`
heading). Without one, the title is the plain text of the first block, cut to 80 characters; an empty note is
titled `Untitled`. Writers end a non-empty body with exactly one newline.

Inline `<br>` (also `<br/>` and `<br />`, any case) is a hard line break, the same as a line ending in two spaces or
a backslash; other inline HTML is shown as text.

**Checklists** are Markdown task list items (`- [ ] milk`, `- [x] bread`) inside a note. They are part of the note:
ticking one rewrites the marker in the note body (`[ ]` ↔ `[x]`), and they never appear in the todo list. Task list
items are numbered from 0 in document order; that index addresses them.

### Writing files

- Writes are atomic: write `.memo-<random>.tmp` in the target directory, then rename it over the item file. The sync
  layer MUST ignore `.memo-*.tmp` (Syncthing: ignore pattern `(?d).memo-*.tmp`).
- Every change to an item's content or fields sets `updated` to the current time. Changing only `order` does not.
- `created` is set when the core creates the item and never changed afterwards.
- Writers never touch files they do not change.

## Due dates and reminders

All rules use the device's current local date-time `now`; `today` is its date. `reminder_time` is the global
setting of that name (see [Settings](#settings)).

- The **due moment** of a date-only `due` is that date at `reminder_time`; of a date-time `due`, the date-time
  itself.
- **Due status** of an open todo:

  | Status | date-only `due` | date-time `due` |
  |---|---|---|
  | `overdue` | date before `today` | date-time before `now` |
  | `today` | date is `today` | date is `today`, not overdue |
  | `tomorrow` | date is `today` + 1 | same |
  | `upcoming` | date within `today` + 2 … `today` + 7 | same |
  | `later` | anything after that | same |

  Done todos have no due status.
- A todo is **snoozed** while `snoozed_until` is after `now`.
- The **reminder moment** of an open todo with a `due` is its due moment, or `snoozed_until` when that is later.
  Done todos and todos without `due` have no reminder.
- A reminder is **active** from its reminder moment on, until the todo is completed, its `due` changes, or it is
  snoozed. Every device shows active reminders itself; because completing or snoozing rewrites the item file, the
  other devices withdraw their notification as soon as the change syncs in.
- Setting a new `due` removes `snoozed_until`.
- A reminder is identified by its key `<id>@<reminder moment>`; a platform that lets the user dismiss a
  notification remembers dismissed keys locally, so a dismissed reminder stays dismissed until its moment changes.
- Reminders of muted workspaces are left out, see [Muting](#muting).

## Showing later

`show_from` keeps an open todo out of the todo list until it matters. It never affects reminders, search or the
calendar export.

- The **show date** of a todo is:
  - for a lead (`3w`): its `due` date minus the lead (calendar arithmetic, so `1mo` before 31 March is 28 or 29
    February); without a `due` there is no show date;
  - for a date: that date;
  - with a `due`, never later than the `due` date: a todo is never hidden on or after the day it is due.
- An open todo is **later** while its show date is after `today`. From the show date on it is an ordinary open todo.
- A lead follows the `due` when that changes; a date stays put. Changing `due` leaves `show_from` as it is.

## Muting

A workspace can be muted: it then shows no counts or badges outside its own todo list and gives no reminders. All
mute fields live in the workspace's [settings](#settings), so a mute applies on every device; times are local
wall-clock times like `due`. A workspace is **muted at** a moment `t` when either holds:

- **One-off mute:** `muted_until` is `forever` or after `t`, and `muted_from` is absent or not after `t`.
- **Active hours:** the workspace has a schedule (`active_days` or `active_hours` present), `t` lies outside it, and
  `t` is not covered by an unmute override. `t` lies inside the schedule when `t`'s weekday is an active day and
  its time is within `active_hours` (start inclusive, end exclusive). Hours that cross midnight (`22:00-06:00`)
  belong to the day they start on: with `fri` active, Friday 22:00 to Saturday 06:00 is inside.
- **Unmute override:** from `unmuted_at` until the schedule's next switch from inside to outside after it.

Changes, all at `now`:

- **Mute until `u`:** `muted_until` = `u`; `muted_from` stays when a one-off mute is active, else becomes `now`.
- **Unmute** (only when muted now): an active one-off mute ends (`muted_until` = `now`); when the schedule mutes
  `now`, `unmuted_at` = `now`.
- **Setting or removing the schedule** removes `unmuted_at`.
- Expired values stay in the file; they keep defining which past moments were muted. Only the latest one-off mute
  and the latest unmute override are kept: a new one replaces the old, and past moments are then judged by the new
  values (a reminder dropped by an earlier one-off mute can come back once).

A reminder is left out while its workspace is muted now, and for good when its reminder moment was muted: it is
dropped, not delayed. A reminder whose moment was not muted comes back when the mute ends.

## Manual order

`order` is a fractional rank: a non-empty string over the base-62 alphabet `0-9A-Za-z`, compared byte-wise (ASCII
order) after removing trailing `0`s. It represents a fraction between 0 and 1 (`V` is about one half).

- Moving a todo between neighbours A and B writes a rank strictly between their ranks to the moved todo only;
  moving to the top or bottom ranks it before the first or after the last rank.
- The core assigns a rank after the current last one to every todo it creates.
- Todos without a valid `order` sort after all ranked todos (by `created`, then id). A move next to an unranked
  todo first ranks the unranked todos in their current order.
- Equal ranks (two devices inserting at the same spot) are ordered by id. Concurrent moves on two devices only
  change order, never content.

The midpoint of ranks `a < b` (`a` empty for the start, `b` absent for the end) is computed digit by digit:

1. If `b` is present, take the longest common prefix `p` of `a` (padded with `0`) and `b`; when `p` is non-empty,
   the result is `p` followed by the midpoint of the remainders.
2. Let `da` be the first digit of `a` (0 if empty) and `db` the first digit of `b` (62 if absent).
3. If `db - da > 1`, the result is the single digit `⌊(da + db) / 2⌋`.
4. Otherwise, if `b` has more than one digit, the result is `b`'s first digit.
5. Otherwise the result is digit `da` followed by the midpoint of the rest of `a` and the end.

## Conflicts

Syncthing resolves concurrent edits of one file by keeping one version and renaming the other to a conflict copy:

```
<id>.sync-conflict-<YYYYMMDD>-<HHMMSS>-<device>.md
```

`<device>` is the first 7 characters of the losing device's ID. A copy of a copy keeps the first id; the core
attributes it to the item named before the first `.sync-conflict-`.

- Conflict copies are never items and never silently dropped. The core reports them with their item, and in the
  workspace's conflict count.
- A copy whose item file no longer exists is an orphan: reported as a conflict with no current version.
- Resolving a conflict keeps one version: either the current file (all copies are deleted) or one copy (its content
  replaces the current file, its `id` field set to the item id, then all copies are deleted). Merging by hand is
  editing the current version and then keeping it.
- Deleting an item deletes its conflict copies; moving an item to another workspace moves them along.
- An edit that names the body it started from (`edit_note` with `base`) while the file holds a different body, for
  example one that synced in during typing, first copies the current file to a conflict copy with device
  `LOCAL00`, then writes the edit. Both versions stay, and resolving works as for any other conflict.

## Folders

Notes can be sorted into folders inside their workspace. A folder path is one or more folder names joined by `/`
(`Uni/Verification`); every name follows the [workspace name rules](#workspace-names). Folder names are case
sensitive, but two folders whose paths differ only in case cannot be created or renamed into each other.

- A note's `folder` field puts it in a folder. Readers treat an invalid path as absent and report it as an issue.
- Creating a folder, adding a note to a folder, or moving a note into or out of one adds that folder and its
  ancestors to the list when they are missing, so a folder stays when its last note leaves it.
- The folder list is the body of the workspace's `settings.md`: one `- <path>` line per folder, in display order.
  It records folders that have no notes yet and the order of folders. Other lines are ignored.
- The folders of a workspace are the listed paths, every `folder` used by its notes, and all their ancestors.
  Siblings are shown in list order; folders that are not listed follow, by name (case-insensitive).
- Moving a note into or out of a folder changes only its `folder` field and does not change `updated`.
- Renaming a folder renames it and everything below it, in the list and in every note. A folder cannot move into
  itself.
- Deleting a folder removes it and everything below it from the list; their notes move to the deleted folder's
  parent (or out of any folder). Notes are never deleted with a folder.

## Settings

Settings are synced like items, so every device sorts and reminds the same way. A settings file has front matter in
the same format and with the same rules as items (unknown lines kept, known fields first). A missing file, field or
invalid value means the default. The body of a workspace's settings file is its [folder list](#folders).

| File | Field | Value | Default |
|---|---|---|---|
| `<root>/settings.md` | `reminder_time` | `HH:MM`, the reminder time of date-only due dates | `09:00` |
| `<workspace>/settings.md` | `sort` | todo sort mode: `priority`, `due` or `manual` | `priority` |
| | `muted_from`, `muted_until` | a one-off mute: local `YYYY-MM-DDTHH:MM`; `muted_until` may be `forever` | none |
| | `active_days` | comma-separated `mon`…`sun`: the days the workspace is active | every day |
| | `active_hours` | `HH:MM-HH:MM` (start ≠ end, may cross midnight): the active hours on those days | all day |
| | `unmuted_at` | local `YYYY-MM-DDTHH:MM`: when the active hours were last overridden by unmuting | none |

Workspace settings live in the workspace directory, so they move along when a workspace is renamed.

Settings are not content: the fields of a conflict copy of a settings file (`settings.sync-conflict-*.md`) are
ignored, and the core deletes the conflict copies next to a settings file whenever it writes that file. Syncthing
keeps the most recently changed version as the current file, so the last change wins. Folder lists are the
exception: the folders listed in conflict copies count as listed, and are added to the list before the copies are
deleted, so a folder created on two devices at once is never lost.

## Deletion and history

Deleting an item deletes its file; deleting a workspace deletes its directory. There is no trash: history is
Syncthing's file versioning on the server peer only.

## Assumptions

Decisions taken while writing version 1 of this document, open to revision:

- Display texts the core produces (`Untitled`, due labels) are English; localisation is out of scope.
- Settings are last-writer-wins: concurrent changes to a setting on two devices keep the most recent one.
- Hand-made files without front matter are valid items, so notes can be written in any editor.
- Deleting a non-empty workspace needs an explicit `force` flag in the API.
