# Calendar export (CalDAV)

The server peer writes every open todo with a due date into a CalDAV server as calendar events, so deadlines show up
in any calendar client (Bulwark, DAVx⁵, Thunderbird, Apple Calendar). The export is one-way: memo is the source of
truth, and the calendar is a read-only view of it. The protocol is plain CalDAV (RFC 4791) with discovery from RFC 6764,
so any CalDAV server that keeps its calendars on the host of `url` works: Stalwart, Nextcloud, Radicale, Baïkal and
Fastmail among others. iCloud keeps them on a per-account host (`pNN-caldav.icloud.com`); point `url` at that host.

Keywords: **must**, **must not**, **should** as in RFC 2119.

## Scope

| In | Out |
|---|---|
| Open todos with a `due` → `VEVENT` | Writing back from the calendar (edits made there are overwritten) |
| One calendar per workspace, created and owned by the agent | `VTODO` / ticking off in a client |
| Platform `server` only | Desktop and Android |
| CalDAV with Basic auth (app password) | OAuth (Google Calendar), Digest auth |

## Why the server peer

The server peer runs all the time, already holds the whole folder through Syncthing, and runs the same `memo-core` as
every client. That makes it the one place that can keep a shared calendar current without depending on a particular
device being online. Phones see the calendars through their own CalDAV account (DAVx⁵ on Android). The Android app no
longer writes a local calendar.

## Configuration

New optional TOML table `[calendar]`. If it is absent the feature is off. Configuring it on a platform other than `server`
fails validation (same rule as `reminders.enable`).

| Key | Type | Meaning | Default |
|---|---|---|---|
| `url` | URL | CalDAV server, e.g. `https://jmap.luukblankenstijn.nl`; may also be the DAV root (`…/remote.php/dav` on Nextcloud). Must be `https://`, or `http://` on a loopback address | required |
| `username` | string | CalDAV user | required |
| `password_file` | path | App password, **read again before every cycle** (rotated in place by the Secret) | required |
| `time_zone` | IANA name | Zone that floating `due` date-times are interpreted in; checked at start | `Europe/Amsterdam` |
| `timed_duration` | duration | Length of an event for a todo with a due time | `1m` |
| `workspaces` | list of names, optional | Only export these workspaces; absent means all | all |
| `name_prefix` | string | Display name of each calendar is `<name_prefix><workspace>` | `memo · ` |

`password_file` must be mode `0600` (or `0640` with the agent's group), like the other secrets. In the server-peer pod
it is a mounted Secret. Use a dedicated app password: accounts that log in through OIDC (Stalwart) or with two-factor
authentication (iCloud, Fastmail) can't use their normal password for Basic auth.

The time zone database comes from the system (`TZDIR`); the agent image sets `TZDIR` to its bundled `tzdata`.

## Discovery

At the start of a cycle, when the state file holds no calendar home, the agent finds it and caches it:

1. `PROPFIND /.well-known/caldav` on the host of `url` (`Depth: 0`) for `current-user-principal`.
2. If that gives no principal (`404`, another error status, or the property is missing): the same `PROPFIND` on `url` itself.
3. `PROPFIND <principal>` (`Depth: 0`) for `calendar-home-set`.

Redirects are followed by the agent itself (at most 5) with the same method and body, because HTTP clients turn a
redirected `PROPFIND` into a `GET`. **Every request, redirected or not, must go to the origin (scheme, host, port) of
`url`**, because each one carries the password. A redirect or `href` pointing anywhere else stops the cycle with an
error naming that origin; the request is never sent. This also rules out a redirect from `https` to `http`. Paths are never
hardcoded. A cached home on another origin (after `url` changed) is ignored and discovered again. When a home is
discovered, collections and events in the state file that are not under it are forgotten.

## Ownership

Same principle as `managedDevices`: **the agent only ever changes or deletes collections it created itself.**

- Collection path: `<home>/memo-<slug>/` where `slug` is the workspace name lowercased, with every run of characters
  outside `[a-z0-9]` replaced by `-`. If two workspaces end up with the same slug, the second gets `-2`, and so on.
- Before creating a collection the agent checks the path with `PROPFIND` (`Depth: 0`). If it exists and is not in the
  state file, it logs an error and skips that workspace. Never adopt it.
- Otherwise the collection is recorded in the state file **before** the `MKCALENDAR` (as device entries are recorded
  before their `POST`), so a crash never leaves an unowned collection behind.
- `MKCALENDAR` sets `displayname` = `<name_prefix><workspace>`, `supported-calendar-component-set` = `VEVENT`, and
  `calendar-color` (Apple's namespace `http://apple.com/ns/ical/`) from the palette `#4E70C2`, `#E55561`, `#4C663B`,
  `#85539C`, `#D08A2E`, `#2E8C8C` in workspace order. If the server refuses the request with another `4xx` than `405`,
  `404` or `409` (servers fail the whole request when one property is unsupported), the agent retries without the
  colour.
- A collection in the state file that answers `404` is ours and is created again.
- If a workspace disappears (or leaves `workspaces`), `DELETE` its collection and drop it from the state.

## Mapping

One resource per todo: `<collection>/<todo id>.ics`. The todo id is a ULID, so it is safe as a path segment.

| iCalendar | Value |
|---|---|
| `UID` | `<todo id>@memo` |
| `SUMMARY` | todo `text` |
| `DTSTART` / `DTEND` (date due) | `VALUE=DATE` of the due date / the next day (all-day event) |
| `DTSTART` / `DTEND` (date-time due) | due date-time interpreted in `time_zone`, converted to **UTC** (`…Z`) / start + `timed_duration` |
| `CATEGORIES` | workspace name |
| `TRANSP` | `TRANSPARENT` (deadlines don't make you busy) |
| `DTSTAMP` | time of the write |
| `X-MEMO-HASH` | FNV-1a 64 of the content lines above except `DTSTAMP`, as 16 hex digits; see Reconcile |
| `VALARM` | none: memo delivers its own reminders, so a second alarm would mean double notifications |

Timed events use UTC, so the agent never has to emit a `VTIMEZONE`. The conversion happens at the actual date, so DST
is handled. A local time that does not exist (DST gap) moves forward by the gap. The `VCALENDAR` carries
`PRODID:-//memo//calendar//EN` and `VERSION:2.0`. Text values are escaped (RFC 5545 §3.3.11), lines are folded at 75
octets, and lines end in CRLF.

`timed_duration` defaults to one minute, so an event due at 23:59 does not run into the next day.

**Which todos:** open todos (`TodoList.open` and `TodoList.later`) with a `due`, conflicted, snoozed and later ones
included. Done todos, todos
without a due date, and deleted todos are removed from the calendar.

## Reconcile

Runs in its own thread next to the Syncthing reconcile, like `reminders`. A calendar failure never blocks or fails the
Syncthing cycle.

**Triggers:** at start; on every `Store::watch` change (debounced 1 s, as in `reminders.rs`); and every 5 min as a
safety net for edits made on the server.

Per cycle:

1. Read the password file and find the calendar home (see Discovery).
2. Delete the collections of workspaces that are no longer exported.
3. For each exported workspace:
   1. Make sure the collection exists (see Ownership).
   2. `PROPFIND <collection>` with `Depth: 1` for `resourcetype` and `getetag` of every resource.
   3. Build the desired set from `Request::Todos { workspace }`.
   4. For each desired todo:
      - Not on the server: `PUT` with `If-None-Match: *`.
      - On the server, and the state's `hash` differs from the new hash, there is no state entry, **or** the server
        `etag` differs from the state's `etag` (someone edited it in a client): `PUT` with `If-Match: <server etag>`.
      - On the server with an unchanged hash and no `etag` in the state (the server sent none with the last `PUT`):
        take the `etag` from the `PROPFIND`.
      - Otherwise do nothing.
      - Store the returned `ETag` (if any) and the hash in the state.
   5. Every resource in the collection that is not desired: `DELETE` (`404` counts as done).
   6. Save the state file if anything changed.

An idle cycle is one `PROPFIND` per workspace. Nothing is written when the server already matches.

## State file

Added to `agent.json` (schema `version` stays `1`; the field is optional and absent means empty):

```json
{
  "calendar": {
    "home": "https://jmap.luukblankenstijn.nl/dav/cal/luuk/",
    "collections": {
      "Uni": { "href": "https://jmap.luukblankenstijn.nl/dav/cal/luuk/memo-uni/", "addedAt": "2026-12-12T10:30:00Z" }
    },
    "events": {
      "https://jmap.luukblankenstijn.nl/dav/cal/luuk/memo-uni/01JF…QX.ics": { "etag": "\"a1b2\"", "hash": "9f8e…" }
    }
  }
}
```

The calendar thread and the Syncthing reconcile both write this file under the same `flock`. The calendar thread takes
the lock only to save, re-reads the file under it and replaces just `calendar`. The Syncthing cycle keeps the field it
read. Neither overwrites the other's fields, and HTTP calls never run while the lock is held.

## Failures

| Response | Action |
|---|---|
| `401` anywhere, `403` outside `PUT` | Log an error, skip until the next trigger. No tight retry; the password file may be rotated |
| `412 Precondition Failed` on `PUT` | Someone changed the resource in between: drop it from the state; the next cycle redoes step 3.4 |
| Other `4xx` on `PUT` (e.g. a server refusing the event) | Log an error for that event, drop it from the state, continue with the rest |
| `MKCALENDAR` → `409` or `404` (the home is gone) | Forget the home, discover again on the next attempt |
| `507` / `5xx` / network | Exponential backoff: 1 s, doubling, max 10 min |
| `MKCALENDAR` → `405` (already exists) | For a new collection: "exists and not ours", dropped from the state again. For a collection in the state: ours |
| Unreadable password file, invalid XML, other errors | Log an error, retry at the next trigger |
| Redirect or `href` to another origin than `url` | Log an error, send nothing there, retry at the next trigger |

## Tests

`agent/tests/calendar.rs` runs the exporter against an axum fake CalDAV server with `PROPFIND`, `MKCALENDAR`, `PUT` and
`DELETE`, ETags and `If-Match` / `If-None-Match`, a `.well-known` redirect and Basic auth. `agent/tests/syncthing.rs`
checks that a refused export leaves the Syncthing cycle and its state alone.

## Deployment (server peer)

- A Secret with the app password, mounted as `password_file`.
- The `[calendar]` table in the agent config.
- Egress from the server-peer pod to the CalDAV host on 443.
