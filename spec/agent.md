# Agent contract

The agent keeps the local Syncthing's device list and memo folder in line with the registry
(`spec/registry.openapi.yaml`). On desktop it also delivers reminders. Every implementation follows this document:

| Implementation | Platform value | Form | Trigger |
|---|---|---|---|
| Desktop | `linux` | Rust binary, systemd user service (home-manager module) | every 5 min + at start |
| Android | `android` | the same Rust crate as a library, called through UniFFI | on app open, WorkManager job, every 5 min while the always-on service runs |
| Server peer | `server` | the same binary in the server-peer pod, next to Syncthing | every 10 s + at start |

Keywords: **must**, **must not**, **should** as in RFC 2119.

## Fixed values

| What | Value |
|---|---|
| Syncthing folder ID and label | `memo` |
| Peer device name in Syncthing | first 7 characters of its device ID (`P56IOI7`) |
| Ignore line | `(?d).memo-*.tmp` (the core's temp files, see `spec/format.md`) |
| Registry expiry | 1 hour without `PUT` |
| State file | desktop/server `$XDG_STATE_HOME/memo/agent.json` (`~/.local/state/memo/agent.json`); Android: app-private files dir, `agent.json` |

## Configuration

Desktop and server read a TOML file (path from `--config`; the home-manager module writes it). Android passes the
same fields as a UniFFI record; the per-request certificate is supplied by a callback instead of file paths.

| Key | Type | Meaning | Default / per platform |
|---|---|---|---|
| `platform` | `linux` \| `android` \| `server` | Sent to the registry; selects trusted or untrusted behaviour | required |
| `poll_interval` | duration | Time between reconcile cycles | `5m` linux, `10s` server; Android: unused unless always-on (`5m`) |
| `addresses` | list of Syncthing addresses | Sent to the registry as this device's `addresses` | `["dynamic"]`; server peer: its public `tcp://…:22000` (LoadBalancer) |
| `state_file` | path | State file, see below | see Fixed values |
| `registry.url` | URL | Registry base URL, e.g. `https://memo.<domain>` | required |
| `registry.cert_file`, `registry.key_file` | paths | Client certificate and key (PEM). **Read again for every registry request**: vault-agent renews them in place | required; desktop: `cfg.deviceCert` files; Android: callback returning the phone's certificate and key |
| `registry.ca_file` | path | CA bundle to verify the registry's server certificate | system roots |
| `syncthing.url` | URL | Syncthing REST base | `http://127.0.0.1:8384` |
| `syncthing.api_key_file` | path | File containing the REST API key (sent as `X-API-Key`) | desktop: unset, the key is read from Syncthing's `config.xml` (`<gui><apikey>`) at `syncthing.config_xml`; Android: the key the app passed to Syncthing (`STGUIAPIKEY`); server: Secret mounted as file |
| `syncthing.config_xml` | path | Syncthing config, used only to read the API key | `$XDG_STATE_HOME/syncthing/config.xml`, then `$XDG_CONFIG_HOME/syncthing/config.xml` |
| `folder.path` | path | Data folder | linux `$XDG_DATA_HOME/memo`; Android app-private storage; server: volume path |
| `folder.encryption_password_file` | path | Folder password for untrusted (`server`) peers | linux: sops secret; Android: stored by the app after the user entered it once; **server: must be unset** (config error otherwise) |
| `folder.versioning` | Syncthing versioning object | Folder versioning | server only: `{type = "staggered", params = {maxAge = "31536000"}}`; trusted platforms: none, must be unset |
| `syncthing_options` | table, optional | Global Syncthing options the agent enforces (see Options) | linux: unset (home-manager sets them); Android and server: set |
| `reminders.enable` | bool | Deliver reminders (see Reminders) | `true` on linux, must be `false` elsewhere |

The password, API key, key file and state file must be readable by the agent's user only (`0600`, or `0640` with
the device-cert group for the key).

## State file

Written atomically (temp file in the same directory + rename), mode `0600`. A missing file means empty state. An
unparsable file is renamed to `agent.json.corrupt-<unix time>`, logged as an error, and replaced by empty state:
devices recorded only in the lost file are from then on unmanaged and never touched.

```json
{
  "version": 1,
  "deviceId": "P56IOI7-MZJNU2Y-IQGDREY-DM2MGTI-MGL3BXN-PQ6W5BM-TBBZ4TJ-XZWICQ2",
  "managedDevices": {
    "MFZWI3D-BONSGYC-YLTMRWG-C43ENR5-QXGZDMM-FZWI3DP-BONSGYY-LTMRWAD": {
      "platform": "server",
      "addedAt": "2026-12-07T10:15:04Z"
    }
  },
  "managedShares": [
    "MFZWI3D-BONSGYC-YLTMRWG-C43ENR5-QXGZDMM-FZWI3DP-BONSGYY-LTMRWAD"
  ],
  "lastRegistrySync": "2026-12-07T10:15:04Z",
  "notifications": {
    "<reminder key>": 4711
  }
}
```

| Field | Type | Meaning |
|---|---|---|
| `version` | integer, `1` | Schema version; an unknown higher version stops the agent with an error (no downgrade) |
| `deviceId` | device ID or absent | Own Syncthing ID last read from `/rest/system/status`; lets the agent register before Syncthing answers |
| `managedDevices` | map device ID → object | **Exactly the devices this agent added to Syncthing.** Only these are ever changed or removed |
| `managedDevices.*.platform` | `linux` \| `android` \| `server` | Platform from the registry when last applied |
| `managedDevices.*.addedAt` | RFC 3339 UTC | When the agent added it (diagnostics only) |
| `managedShares` | list of device IDs | **Exactly the entries this agent added to the `memo` folder's `devices`.** Only these are ever changed or removed; includes unmanaged devices the agent shared the folder with |
| `lastRegistrySync` | RFC 3339 UTC or absent | Last cycle with a successful `GET /devices` (diagnostics only) |
| `notifications` | map reminder key → freedesktop notification ID | Desktop only: notifications currently shown, see Reminders |

## Reconcile cycle

One cycle at a time per device: a cycle holds an exclusive lock (`flock` on `<state_file>.lock`; on Android
additionally a process-wide mutex) so app open, WorkManager and the always-on service never overlap.

Definitions: **trusted** = own platform is `linux` or `android`. **Peers** = registry devices other than self.

1. **Own ID.** `GET /rest/system/status` → `myID`. If it differs from the state's `deviceId`, store the new one and,
   once the registry is reachable, `DELETE /devices/{old}` on the registry (ignore `404`). If Syncthing is
   unreachable, continue with the state's `deviceId` for steps 2–3 only, then stop the cycle and retry with
   backoff (see Failures). Without any ID, retry with backoff.
2. **Register.** `PUT /devices/{myID}` with `{"platform": <platform>, "addresses": <addresses>}`, certificate and key
   freshly read from disk. On Android this runs first on every app open, before anything else touches Syncthing.
3. **Fetch.** `GET /devices`. The result counts as **valid** only if the request succeeded and the list contains
   `myID`. Entries whose ID or addresses fail the registry's patterns are dropped and logged.
4. **Desired peers** `P`. If the list is valid: all peers, except that a trusted device without a configured
   encryption password leaves out `server` peers (logged as an error every cycle; plaintext never goes to a server).
   If the list is not valid: steps 7–9 add and remove nothing; Syncthing keeps its current devices and sharing.
5. **Folder.** `GET /rest/config/folders/memo`.
   - Missing (`404`): take `GET /rest/config/defaults/folder`, set the fields from the folder table below with
     `devices` = self only, and `POST /rest/config/folders`.
   - Present with a different `path`: log an error and stop the cycle; the agent never moves a folder.
   - Present with other fields from the folder table differing (`type`, `maxConflicts`, `versioning`, `paused`):
     `PATCH /rest/config/folders/memo` with those fields.
6. **Ignore line** (trusted only; receive-encrypted folders have no ignore patterns).
   `GET /rest/db/ignores?folder=memo`; if `ignore` lacks the exact line `(?d).memo-*.tmp`, append it and
   `POST /rest/db/ignores?folder=memo` with `{"ignore": [<all existing lines, unchanged and in order>, "(?d).memo-*.tmp"]}`.
   Comments, `#include` lines and the user's own patterns stay as they are. A new folder is shared with no peer
   before this step has run, so temp files are never offered to anyone.
7. **Add and update devices.** `GET /rest/config/devices`. For each peer `p` in `P`:
   - Not in Syncthing: first record `p` in `managedDevices` and save the state file, then
     `POST /rest/config/devices` with `GET /rest/config/defaults/device` plus the device fields below.
   - In Syncthing and managed: if `name`, `addresses` or `untrusted` differ from the device fields below,
     `PATCH /rest/config/devices/{p}` with those fields; update `platform` in the state.
   - In Syncthing but not managed (added by hand or by anything else): leave the device entry untouched. It is still
     shared the folder in step 8, because the registry says it is a member.
8. **Share.** Compare the folder's current `devices` with self + every `p` in `P` that exists in Syncthing:
   - `p` without a folder entry: add `{deviceID: p, introducedBy: "", encryptionPassword: <per untrusted rules>}`
     and record `p` in `managedShares` (state saved before the `PATCH`).
   - Entry in `managedShares`: set `encryptionPassword` per the untrusted rules; if its ID is no longer in `P`,
     drop the entry and remove it from `managedShares`.
   - Any other entry (self, or shares added by hand or by Nix): kept exactly as it is.

   If anything changed, `PATCH /rest/config/folders/memo` with the full resulting `devices` array.
9. **Remove.** For each ID in `managedDevices` that is not in `P`: `DELETE /rest/config/devices/{id}` (`404` counts
   as done), then remove it from `managedDevices` and save. Removing a device never deletes files; a device that
   returns is added again and Syncthing exchanges indexes as for any new peer.
10. **Options** (only if `syncthing_options` is configured): see Options.
11. Save the state file with `lastRegistrySync` if the list was valid.

Order matters: devices exist before the folder references them (7 before 8), and leave the folder before they are
deleted (8 before 9). The agent compares before writing and sends nothing when Syncthing already matches, so an
idle cycle is three reads against Syncthing and two requests to the registry.

### Folder fields

| Field | Trusted (`linux`, `android`) | Server |
|---|---|---|
| `id`, `label` | `memo` | `memo` |
| `path` | `folder.path` | `folder.path` |
| `type` | `sendreceive` | `receiveencrypted` |
| `fsWatcherEnabled` | `true` | `true` |
| `maxConflicts` | `-1` (keep every conflict copy; the core surfaces them) | default |
| `versioning` | none (`{"type": ""}`) | `folder.versioning` |
| `paused` | `false` | `false` |

### Device fields

| Field | Value |
|---|---|
| `deviceID` | peer ID |
| `name` | first 7 characters of the ID |
| `addresses` | the registry's `addresses` for the peer |
| `untrusted` | trusted agent: `true` for `server` peers, `false` otherwise; server agent: `false` for every peer |
| `introducer` | `false` |
| `autoAcceptFolders` | `false` |

### Untrusted handling

| Own platform | Peer platform | Device `untrusted` | Folder entry `encryptionPassword` |
|---|---|---|---|
| `linux` / `android` | `linux` / `android` | `false` | `""` |
| `linux` / `android` | `server` | `true` | the folder password; peer skipped if no password is configured |
| `server` | any | `false` | `""` (the server never has the password; its folder is `receiveencrypted`, and server peers sync with each other in normal mode) |

- All trusted devices must use the same password, so data one device put on the server is readable by all others.
- The password is read from its source at the start of every cycle; after a rotation the next cycle updates the
  `encryptionPassword` of every `server` share in `managedShares` (step 8).
- The password never leaves the device: it is not sent to the registry, not logged, and not written to the state
  file.
- `untrusted: true` on server devices makes Syncthing refuse to send them plaintext even if a share were
  misconfigured.

### Options

Global Syncthing settings ("public discovery, public relays and usage reporting are disabled on every device") are
owned by whoever configures Syncthing on that platform: the **home-manager module** on desktop (through
`services.syncthing.settings.options`), the **agent** on Android and the server peer (no other configuration
management exists there). The agent enforces them only when `syncthing_options` is configured, so desktop has a
single owner:

| `syncthing_options` key | Syncthing option (`/rest/config/options`) | Value |
|---|---|---|
| `discovery` | `globalAnnounceServers` = [`discovery`], `globalAnnounceEnabled` = `true`; absent: `globalAnnounceEnabled` = `false` | own stdiscosrv URL, with `?id=<server device ID>` if its certificate is self-signed |
| `relay` | `listenAddresses` = [`tcp://0.0.0.0:22000`, `quic://0.0.0.0:22000`, `relay`], `relaysEnabled` = `true`; absent: `relaysEnabled` = `false` | own strelaysrv, `relay://relay.<domain>:22067/?id=<relay ID>`; leaving out `dynamic+https://relays.syncthing.net/endpoint` keeps public relays off |
| (always) | `urAccepted` = `-1`, `crashReportingEnabled` = `false`, `autoUpgradeIntervalH` = `0` | usage reporting, crash reporting and Syncthing's self-upgrade off |

The agent `GET`s `/rest/config/options` and `PATCH`es only the keys that differ. If
`GET /rest/config/restart-required` then reports `requiresRestart: true`, it calls `POST /rest/system/restart`.
Local (LAN) discovery stays at Syncthing's default.

## Syncthing REST endpoints used

All requests carry `X-API-Key`. Nothing else in the REST API is used; in particular pending devices and folders
(`/rest/cluster/pending/*`) are never accepted: membership only comes from the registry.

| Endpoint | Method | Purpose |
|---|---|---|
| `/rest/system/status` | GET | `myID`; doubles as the liveness check |
| `/rest/config/devices` | GET | Current devices (managed and unmanaged) |
| `/rest/config/defaults/device` | GET | Template for new devices |
| `/rest/config/devices` | POST | Add a device |
| `/rest/config/devices/{id}` | PATCH | Update a managed device's `name`, `addresses`, `untrusted` |
| `/rest/config/devices/{id}` | DELETE | Remove a managed device |
| `/rest/config/folders/memo` | GET | Read the folder (`404` if missing) |
| `/rest/config/defaults/folder` | GET | Template for creating the folder |
| `/rest/config/folders` | POST | Create the folder |
| `/rest/config/folders/memo` | PATCH | Update `devices`, `type`, `maxConflicts`, `versioning`, `paused` |
| `/rest/db/ignores?folder=memo` | GET, POST | Ensure the ignore line (trusted only) |
| `/rest/config/options` | GET, PATCH | Options, only with `syncthing_options` |
| `/rest/config/restart-required` | GET | After an options change |
| `/rest/system/restart` | POST | Only if an options change requires it |

Config changes through these endpoints apply immediately; device and folder changes need no restart.

## Failures

| Failure | Behaviour |
|---|---|
| Registry unreachable, TLS error, `5xx`, unreadable certificate or key | The list is not valid: no device is added or removed, sync between known devices continues. Retry at the next poll, no faster. Log at state change (ok → failing → ok), not every cycle |
| Registry `400` on `PUT` | Configuration bug (bad `addresses`, wrong platform): log an error, continue with `GET` |
| `GET /devices` lacks own ID | Treated as registry failure (protects against wiping peers on a stale or empty response) |
| Syncthing unreachable or `5xx` | Registration (steps 1–3) still runs with the cached ID. Retry the cycle with exponential backoff: 1 s, doubling, capped at `poll_interval` (Android: at most 3 attempts per trigger; the next trigger retries) |
| Syncthing `4xx` on a config call | Log the response, stop the cycle (the state file is already consistent with what was applied), retry at the next poll |
| State file cannot be written | Stop the cycle before the Syncthing change that needed it |
| Folder path differs | Log an error, stop the cycle |
| No `encryption_password_file` configured on a trusted device | `server` peers are not added (and removed if managed); everything else proceeds |
| `encryption_password_file` configured but unreadable or empty | Logged as an error every cycle. New `server` peers are not added; managed ones are held: their device entries and folder shares stay exactly as they are until the password is readable again |
| `encryption_password_file` set on a `server` agent, or `folder.versioning` on a trusted one | Configuration error: refuse to start |

The agent never exits on a runtime failure; desktop and server log to stderr (journald / container log). Nothing is
shown to the user: frontends never show peers, devices or sync configuration.

## Registry expiry interplay

- The registry drops a device after 1 hour without `PUT`. Poll intervals (10 s server, 5 min laptop) are far below
  that, so a running agent is never dropped. Agents never compare `lastSeen` with their own clock.
- A dropped device disappears from every agent's Syncthing at that agent's next poll (step 9), and comes back
  when it registers again: the server peer re-adds it within 10 s, laptops within 5 min.
- The phone is dropped often (Doze defers WorkManager past an hour). On app open it registers first, the server
  peer accepts it within seconds, and the phone syncs through the server until the laptops catch up.
- A reinstalled device has a new ID: it registers under that ID; the old one expires within an hour (or right away
  through the `DELETE` in step 1 if the state file survived) and every agent removes it on its next poll.
- Removal for good (lost device): revoke its certificate; it then expires within 1 hour plus one poll interval.

## Reminders (desktop)

Desktop agents with `reminders.enable` also deliver reminders; Android uses AlarmManager in the app instead. The
core decides what is due; the agent only displays. Request and response shapes are in `spec/api.md` (core request
`reminders`); the agent links the core crate directly.

- Ask the core for `reminders` at start, after every change in the data folder (inotify, debounced ~1 s, which
  includes changes arriving through Syncthing), after resume from suspend, and at least once a minute.
- For each returned reminder whose `key` is not in `notifications`: show it with `org.freedesktop.Notifications`
  `Notify` and store `key → notification ID`. A reminder already shown is not shown again.
- For each key in `notifications` that the core no longer returns (done, snoozed or deleted, here or on another
  device): `CloseNotification` and drop the key. This is how a reminder handled on one device is withdrawn here.
- Notification text and actions come from the core's response as specified in `spec/api.md`.
- `notifications` lives in the state file so a restarted agent neither repeats nor orphans notifications.

## Security notes

- Registry access relies entirely on mTLS at the ingress with device-role certificates. Any such certificate can
  register, refresh or delete any device ID and claim any platform; a certificate holder that registers a device as
  `linux` gets plaintext. This is the accepted single-user risk from `PLAN.md` (Risks): revoke certificates of lost
  devices.
- The agent verifies the registry's server certificate (`registry.ca_file` or system roots) and never disables
  verification.
- The agent changes only the `memo` folder's settings, the folder entries in `managedShares` and the devices in
  `managedDevices`. A device or folder share added any other way is never modified or removed, whatever its name.
  Losing the state file can only make the agent touch less, never more.
- `introducer` and `autoAcceptFolders` stay `false` and pending requests are never accepted, so no peer can pull
  other devices or folders into the mesh.
- Secrets (password, API key, private key) are never logged, never sent to the registry and never stored in the state
  file.
- The Syncthing REST API is bound to localhost (desktop, Android) or the pod's loopback (server); the agent accepts
  only an `http://` URL on a loopback address (`127.0.0.1`, `::1`, `localhost`) and refuses anything else at start.

## Decisions

- **The agent creates and owns the `memo` folder on every platform**, the same way it owns devices. The home-manager
  module therefore does not declare the folder in `services.syncthing.settings.folders` (`syncthing-init` posts each
  declared folder whole, at every login and on config changes, which drops the agent's shares); it only passes
  `folder.path` to the agent.
- **Global options**: home-manager module on desktop, agent (`syncthing_options`) on Android and the server peer.
- Ownership is per entry, for devices (`managedDevices`) and folder shares (`managedShares`) alike: the agent only
  changes or removes what it added itself. An unmanaged device that is a registry member is shared the folder (that
  share is managed), but its device entry is never edited. A pre-existing share is left alone even when the registry
  lists that device, so a password rotation does not reach it.
- Server peers share with every registry device, other server peers included (Syncthing syncs encrypted data between
  untrusted devices in normal mode).
- File versioning only on the server peer: staggered, one year by default.
- Trusted folders keep every conflict copy (`maxConflicts: -1`), because the core surfaces and resolves them.
- The ignore line is only managed on trusted devices; receive-encrypted folders never see plaintext names.
- The state file records a device as managed before it is added, so a crash between the two never leaves an
  unmanaged leftover (a stale managed entry for a device that was never added is harmless: its `DELETE` gets `404`).
- A corrupt state file is set aside and replaced by empty state rather than blocking the agent.
- An agent whose Syncthing ID changed deletes its old ID from the registry once, instead of waiting for expiry.
- Android always-on mode polls every 5 minutes like a laptop.
