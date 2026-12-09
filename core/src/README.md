# memo data folder

This folder holds memo's notes and todos. Every device running memo (phone, laptops, the server peer) syncs it with
Syncthing, so whatever you change here shows up everywhere within seconds to minutes. memo created this file and
never reads it; you can delete it, and memo writes it again only when it is missing.

**Agents: if the `memo` command is available, use it** (`memo --help`, `memo add <workspace> "text"`,
`memo json '<request>'`). It writes files exactly as described below. Edit files by hand only when it is not.

## Layout

```
README.md                  this file
settings.md                global settings (reminder_time)
<workspace>/               every directory not starting with "." or "~" is a workspace
  settings.md              workspace settings (sort)
  todo/<id>.md             one file per todo
  notes/<id>.md            one file per note
```

Leave `.stfolder`, `.stignore`, `.stversions` and other dot-entries alone: they belong to Syncthing.

## Adding a todo

Create `<workspace>/todo/<id>.md`. The id is the file name without `.md`: use a new ULID (26 characters,
Crockford base32, upper case, for example `01JF3Q8V6Y2K7M4N9P0R1S2T3V`) so ids never collide between devices. Any
other unique name without `/`, `\` or a leading `.` also works.

```
---
id: 01JF3Q8V6Y2K7M4N9P0R1S2T3V
done: false
due: 2026-12-24
priority: medium
created: 2026-12-09T16:00:00Z
updated: 2026-12-09T16:00:00Z
---
Buy a present for mum

Optional details in Markdown after a blank line.
```

- First line of the body: the todo's text. Everything after a blank line: details.
- `id`: same as the file name.
- `done`: `true` or `false`.
- `due` (optional): `YYYY-MM-DD` (whole day, reminder at the global `reminder_time`, default 09:00) or
  `YYYY-MM-DDTHH:MM` (local wall-clock time, no time zone).
- `priority`: `low`, `medium` or `high`. Leave it out for `medium`.
- `created` / `updated`: UTC timestamps; set both to now.
- Leave `order` out: new todos without it sort after the existing ones in manual order.

To complete a todo, set `done: true` and update `updated`. To delete one, delete its file.

## Adding a note

Create `<workspace>/notes/<id>.md` with the same front matter but only `id`, `created` and `updated`, followed by
Markdown. A first `# Heading` is the note's title. Checklists are task list items (`- [ ] milk`, `- [x] bread`).

## Rules

- One `key: value` per front matter line, plain values, no nesting. Keep lines you don't understand as they are.
- Write the file in one go (write to a temporary name like `.memo-x.tmp` in the same directory, then rename), so a
  half-written file never syncs.
- Files named `<id>.sync-conflict-…md` are conflicting versions from two devices; leave them for the user to
  resolve in memo.
- Workspace names: 1–64 characters, not starting with `.` or `~`, none of `/ \ : * ? " < > |`. Create a workspace
  by creating its directory with empty `todo/` and `notes/` subdirectories.

The full format: https://github.com/LuukBlankenstijn/memo/blob/main/spec/format.md
