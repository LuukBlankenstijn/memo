# memo — plan

Notes and todos in free-form workspaces, the same look and behaviour on every device, synced peer to peer
without a hosted service.

## Goals

- Notes and todos, grouped in free-form workspaces (work, personal, …) that never mix.
- Frontends: Noctalia bar plugin, Android app with home-screen widgets; later a desktop app or Hyprland plugin.
- One shared core, so every frontend behaves and looks the same.
- Fully self-managed sync: no third-party services, device-to-device where possible.
- Adding a device needs no manual linking on the other devices.
- Search across notes and todos, in one workspace or all of them.
- Due dates with reminders, as notifications on desktop and phone.
- Notes in Markdown, including checklists inside notes.

### Non-goals

- Sharing workspaces with other people: single user only. The registry and security model assume every device is
  yours.
- Recurring todos.
- History or undo beyond Syncthing's file versioning.

## Architecture

```mermaid
flowchart LR
  spec[spec + conformance fixtures] --> core[Rust core: storage, rules, view models]
  tokens[design tokens] --> gen[codegen]
  core --> uniffi[UniFFI] --> android[Android app + Glance widgets]
  core --> cabi[C ABI] --> hypr[Hyprland plugin / desktop app, later]
  core --> cli[CLI, JSON] --> noctalia[Noctalia plugin, Luau]
  gen --> android & hypr & noctalia
  folder[(data folder)] <--> core
  syncthing[Syncthing] <--> folder
  agent[agent] --> syncthing
  agent -- mTLS device cert --> registry[registry, cluster]
```

- **Shared behaviour, not shared widgets.** Noctalia (Luau `ui.*`), Android Glance and Hyprland (C++) have no
  common UI toolkit. The core produces view models (rows, labels, counts, badges, allowed actions); frontends only
  render them. Design tokens (colours, spacing, icons, priority colours) live in one file and are generated into
  Luau, Kotlin and C++ constants.
- **Bindings.** UniFFI for Kotlin; a C ABI for C++; a JSON CLI for Noctalia, which can only spawn processes
  (`noctalia.runAsync` / `noctalia.runStream`), not load native libraries.
- **No sync logic in the core.** The core reads and writes the data folder and reacts to changes; Syncthing moves
  files. A custom sync engine can replace Syncthing later without touching frontends, as long as the folder format
  holds.
- **Search in the core.** Titles and todo text: fuzzy matching with `nucleo` (fzf-style, Rust, embeddable on every
  platform). Note bodies: exact word matching, ranked below title hits; fuzzy matching on long text matches almost
  anything. A full scan is fast enough at this size; an index (e.g. SQLite FTS) can come later behind the same API.
- **Reminders.** The core decides when an item is due; the platform delivers. Desktop: the agent (already a user
  service for sync) watches due dates and sends freedesktop notifications. Android: AlarmManager for exact times,
  rescheduled after every sync and after reboot.
- **Markdown.** The core parses notes into a fixed structure (headings, lists, checklists, links, code); each
  frontend renders that structure, so all render the same subset. Glance widgets show a plain-text version.
- **Checklists in notes are part of the note.** Ticking one edits the note; they do not appear in the todo list
  and have no due dates. Todos are always separate items.

## Repo layout

```
spec/            format.md, registry API (OpenAPI), agent contract, conformance fixtures
core/            Rust crate: model, storage, rules, view models
bindings/ffi/    UniFFI + C ABI
cli/             JSON CLI for scripting frontends
agent/           Rust: registry client + Syncthing REST driver (service on desktop, library on Android)
registry/        registry service
tokens/          design tokens + codegen
frontends/
  noctalia/
  android/
  hyprland/      later
nix/             home-manager module
flake.nix        packages, home-manager module, Noctalia plugin
```

## Data format

- Location: `$XDG_DATA_HOME/memo/` on desktop (data, not state: it is the app's own content). On Android: the
  app's private storage.
- Every direct subfolder is a workspace; the folder name is the workspace name. Workspaces are free-form: the core
  creates, renames and deletes them.
- One file per item: `<workspace>/todo/<ulid>.md` and `<workspace>/notes/<ulid>.md`. One item per file keeps
  Syncthing conflicts down to concurrent edits of the same item; ULID names never collide across devices.
- Front matter: `id`, `done`, `due`, `priority`, `order`, `snoozed_until`, `created`, `updated`. Body is Markdown.
- Note title: the first `# heading` of the body, so notes read naturally in any editor. Todos have their text as
  the first line of the body.
- `due`: either a date (`2026-12-09`, all day, reminder at a configurable default time) or a local date-time
  (`2026-12-09T14:00`). Local time, no time zone: a due time stays at the wall-clock time when travelling.
- `priority`: fixed set `low`, `medium`, `high`.
- Todo order: sorting by priority and due date, or manual order via `order` (drag). `order` is a fractional rank
  string (fractional indexing): a drag sets a rank between the two neighbours and rewrites only the moved item's
  file. Integer positions would rewrite every file in between, each a possible conflict. A concurrent reorder on two
  devices only affects order, never content.
- Reminders are cleared everywhere: every device notifies, and completing (`done`) or snoozing (`snoozed_until`)
  on one device makes the others withdraw their notification as soon as the change arrives through sync.
- Syncthing conflict copies (`*.sync-conflict-*`) are surfaced by the core and resolved through the UI, never
  silently dropped.
- The spec ships conformance fixtures (input folder → expected view models) that the core and every frontend must
  pass.

## Sync

Syncthing does the transfer. Discovery and relaying run on your own cluster; device membership comes from a small
registry.

### Cluster components (Flux)

- **stdiscosrv**: discovery, so devices find each other's addresses.
- **strelaysrv**: relay for networks where no direct connection is possible. Private relay, not in the public
  pool. Plain TCP (22067): LoadBalancer or NodePort Service, not an HTTP Ingress.
- **Syncthing server peer** (with its own agent): always online so the phone syncs while the laptops are off.
  Registered as **untrusted**: it stores only encrypted data and never has the folder password.
  File versioning is enabled on this peer only (keeps the laptops and phone small). It is a disaster safety net,
  not an undo feature: the old versions are encrypted in the peer's `.stversions`, so restoring means copying them
  off the server and running `syncthing decrypt --password … --folder-id …`. Nothing in the frontends shows them.
- **registry**: device list. See below.

Public discovery, public relays and usage reporting are disabled on every device.

### Registry

- **No authentication of its own.** It sits behind the cluster ingress, which enforces mTLS against the own CA
  (OpenBao PKI), the same way Loki and Mimir are protected. Whatever passes the ingress is one of your devices.
- A NetworkPolicy allows only the ingress to reach the registry; otherwise anything inside the cluster could
  register a device.
- Restrict the ingress to certificates of the device role (`pki-hosts`), so other certificates from the same CA
  cannot join.
- API:
  - `PUT /devices/{syncthing-id}`: platform, addresses. Registers the caller and refreshes its last-seen time.
    No names: the Syncthing device ID is the only identity, and the agent labels peers in Syncthing with the
    short form of that ID. Nothing to configure, nothing the user sees.
  - `GET /devices`: all devices.
  - `DELETE /devices/{syncthing-id}`: removes one (admin use, e.g. `curl` with a device cert).
- Devices not seen for 1 hour are dropped. Harmless: a device that comes back re-registers on its next poll and
  gets everything again. This also cleans up the old IDs of reinstalled devices without manual work.
- Interval relationship (the phone is dropped often, because Doze defers its background polls):
  - The server peer's agent polls every 10 seconds. It is always on and the phone's main sync partner, so a phone
    that re-registers when the app opens is accepted by the server within seconds instead of minutes.
  - Laptop agents poll every 5 minutes; until they catch up, the phone syncs through the server peer.
  - The 1-hour expiry stays well above the laptop poll interval, so an online laptop is never dropped.
  - On app open, the Android agent registers before starting Syncthing's connections.
- Storage: SQLite on a persistent volume.
- No approval step: a valid device certificate is the approval.

### Agent

- Runs on every device. Registers its own Syncthing device ID, fetches the device list, and applies it to the local
  Syncthing through the REST API: adds devices, removes deleted ones, shares the memo folder with them.
- Authenticates to the registry with the device's existing client certificate (desktop: `cfg.deviceCert`
  `certFile`/`keyFile`; Android: the phone's certificate).
- **Reloads the certificate and key for every registry request.** vault-agent renews them in place; loading them
  once at startup breaks at the first renewal.
- Touches only what it manages: the memo folder and the devices it added itself. The agent keeps the IDs it added
  in its own state file (`$XDG_STATE_HOME/memo/agent.json`; app storage on Android) and only ever removes devices
  from that set. A Syncthing device added any other way is never touched, whatever its name.
- Polls the registry every few minutes and once at startup, refreshing its own registration each time. If the
  registry is down, sync between known devices continues; only membership changes wait.
- The folder encryption password for the untrusted server peer is local to each trusted device (sops on Nix,
  entered once in the Android app) and never sent to the registry.
- Invisible to the user: frontends never show peers, devices or sync configuration. Device membership is purely
  between agents and the registry.

### Who owns the Syncthing configuration

The agent, on every platform, with the registry as source. It creates and owns the `memo` folder object as well as
the devices: Syncthing stores a folder's shares inside the folder object, and home-manager's `syncthing-init` posts
each declared folder whole at every login, which would drop the agent's shares. On Nix the home-manager module
therefore does not declare the folder (it only passes its path to the agent) and sets
`services.syncthing.overrideDevices = false` and `overrideFolders = false` (home-manager defaults both to `true`
and `syncthing-init` would then delete the agent's devices and folder at every login). Side effect: it no longer
prunes manually added Syncthing devices or folders either; the module documents this.

### Adding a device

```mermaid
sequenceDiagram
  participant D as New device (agent)
  participant R as Registry
  participant O as Other agents
  D->>R: PUT /devices/{id} (mTLS device cert)
  O->>R: GET /devices
  R-->>O: list including the new device
  O->>O: add device, share folder (Syncthing REST)
  D->>R: GET /devices
  D->>D: add peers, share folder
```

### Risks

- Every certificate the device role of the CA issues can read your notes. Removing a device for good means
  revoking its certificate in OpenBao (the ingress must check revocation) or letting it expire; while the
  certificate is valid the device simply re-registers. After that, the 1-hour expiry drops it.
- A removed device keeps the data it already synced. To lock it out of the encrypted server copy as well, rotate
  the folder password.
- Removal only takes effect once every agent has fetched the device list again.

## Android

- Syncthing embedded: the Go binary cross-compiled per ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`), shipped in the
  APK, run as a child process and driven over its REST API (as Syncthing-Fork does). Syncthing is MPL-2.0, so
  bundling it is fine.
- Core and agent through UniFFI.
- Minimum Android 12 (API 31), for full Glance widget support.
- Data in app-private storage: no storage permissions needed.
- Background sync is a setting:
  - Default: while the app is open, plus periodic WorkManager jobs (minimum 15 minutes, deferred by Doze).
  - Always on: a foreground service with a permanent notification; fresher, costs battery.
- Glance home-screen widgets, one workspace each (picked when placing the widget): its open todos with a check-off
  button, and a `+` button to add a todo.
- Quick capture: a share target (shared text becomes a note or todo) and a Quick Settings tile to add a todo.
- Cost to budget for: Rust in the Gradle build (cargo-ndk + UniFFI), and the Go cross-build for Syncthing.
- Exact reminder times: `SCHEDULE_EXACT_ALARM` is denied by default since Android 14, and `USE_EXACT_ALARM` is
  reserved for alarm and calendar apps. The app asks the user to allow exact alarms once; without it, reminders use
  inexact alarms and can arrive a few minutes late.
- Withdrawing a reminder that was handled on another device only happens once the phone has synced, so with
  periodic background sync it can stay visible for up to the WorkManager interval (minimum 15 minutes).

## Updates

Each build declares its own update target at build time; the update logic lives in the core, built on the
`self_update` crate (GitHub releases of this repo).

| Build | Update target |
|---|---|
| Nix | None. The binary lives in the read-only Nix store; updates come from bumping the flake input. Self-update is compiled out. |
| Android | APK from the GitHub release. `self_update` replaces executables and cannot install an APK: the app downloads the APK, verifies it, and installs it through `PackageInstaller` with `setRequireUserAction(USER_ACTION_NOT_REQUIRED)` (API 31+), which updates silently as long as the app is the installer of record for itself. The first install must set that up: `adb install -i <package>` or an install from within the app, not a browser download (which makes the browser the installer of record and brings back the confirmation prompt). |
| Cluster (registry, server peer agent) | None. Container images, updated through Flux. |
| Other desktops (later) | `self_update` replaces the binary in place. |

Releases are signed; the updater verifies the signature before installing anything.

## Nix integration

- The memo flake exports a home-manager module, roughly:

  ```nix
  programs.memo = {
    enable = true;
    registry = "https://memo.<domain>";
    discovery = "https://disco.<domain>";
    relay = "relay://relay.<domain>:22067";
    clientCert = { certFile = …; keyFile = …; };
    encryptionPasswordFile = …;
  };
  ```

  It configures `services.syncthing` (own discovery/relay, public services off, override flags off) without
  declaring the memo folder, passes the folder path to the agent, runs the agent as a user service, and installs the
  CLI. It exposes the Noctalia plugin as a package but does not touch the Noctalia configuration. No device IDs
  anywhere in Nix.
- Registry, discovery and relay are required options without defaults, so the module stays independent of any
  domain.
- In nix-config:
  - New option `cfg.userConfig.memo.enable` (same pattern as `omp` and `git`) that sets `programs.memo`; the server
    addresses are set once there for both laptops; encryption password in sops.
  - `modules/device-cert.nix` adds only users with Zen's `desktop.browser.deviceCert.enable` to the certificate
    group (`browserUsers`). Change that condition to "browser cert **or** memo enabled", so the agent can read
    the `0640 root:<group>` key without depending on Zen.
  - Noctalia: bar widget and hotkey are set in `users/config/gui/noctalia.nix`, next to `claudebar`. The memo
    plugin runs next to `nightwatch75/todo` for now; no migration of the old todo list.
  - zenbook impermanence: nothing to do; `modules/persistence.nix` already persists all of `/home/luuk`.

## Phases

Build everything first, then deploy. Build tracks after the spec can run in parallel; a track only waits for the
tracks in its "Needs" column.

### Build (memo repo)

| Track | What | Needs |
|---|---|---|
| 0. Spec | Data format, workspaces, conflict handling, view models, registry API (OpenAPI), agent contract, conformance fixtures | — |
| 1. Core + CLI | Rust core (storage, rules, search, Markdown, view models), JSON CLI | 0 |
| 2. Design tokens | Token file + codegen for Luau, Kotlin, C++ | 0 |
| 3. Registry | Registry service, SQLite, expiry, container image | 0 |
| 4. Agent | Registry client, Syncthing REST driver, own-device state file; reminders | 0; 1 for reminders |
| 5. Bindings | UniFFI (Kotlin) and C ABI | 1 |
| 6. Noctalia plugin | Bar widget, panel, workspace switcher, search | 1, 2 |
| 7. Home-manager module | Syncthing, agent user service, CLI, plugin package | 1, 4, 6 |
| 8. Android app | Embedded Syncthing, core + agent via UniFFI, widgets, quick capture, reminders, background-sync setting | 2, 4, 5 |
| 9. Release pipeline | Signing, GitHub releases, container images, Android self-update | 3, 8 |

### Deploy

| Step | Where | What |
|---|---|---|
| 1 | cluster (Flux) | Registry behind mTLS ingress + NetworkPolicy, stdiscosrv, strelaysrv (TCP 22067), Syncthing server peer (untrusted, versioning on) with agent |
| 2 | nix-config | `cfg.userConfig.memo`, server addresses, sops password, device-cert group condition, Noctalia widget + hotkey next to `nightwatch75/todo` |
| 3 | phone | First install via `adb install -i <package>` (silent self-updates afterwards) |

### Later

- Desktop app / Hyprland plugin through the C ABI.
- Remove `nightwatch75/todo` once memo has replaced it.

## Open decisions

- Noctalia hotkey for memo (`mod+shift+T` stays with To Do while both run).
