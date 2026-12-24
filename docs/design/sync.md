# Design: sync between your own machines

Status: **approved 2026-12-24; all six phases built**: the sync engine, minutes PDFs, the screens and hardening inside the app (off until set up), and the server in `sync-server/` with an install script. Written 2026-12-24.

## 1. Goal

Use Cadenze on several Macs (say, an office desktop where most meetings happen and one or two laptops) and see the same customers, meetings, tasks and minutes on each, without giving up what Cadenze is today: a local app that works fully offline.

**In scope (version 1):**
- One person, several of their own devices.
- A small server the user runs themselves, such as a low-cost VPS.
- Optional. With sync off, Cadenze behaves exactly as it does now.

**Not in scope yet:**
- Sharing customers with other people, such as an account manager. Section 12 covers how the design leaves room for it.
- A web interface.
- Windows and Linux clients. They should work unchanged, but they won't be tested in version 1.

## 2. Principles

1. **Local first.** Every device keeps its full local database and works offline. Sync runs in the background and never blocks a meeting.
2. **The server is a mailbox, not a database.** It stores an ordered log of encrypted changes and encrypted files. It can't read customer data, and it makes no decisions about it.
3. **Unreachable from the internet.** The server only listens on a private network that only the user's devices can reach.
4. **Nothing new to trust in the app.** The merge rules are the ones `.cadenze` handoff import already uses and tests: UUIDs, newer `updated_at` wins, task keys re-numbered on collision.
5. **No new failure that loses data.** Every device still makes its local backups. A broken server or a lost key means "sync stopped", never "data gone".

## 3. Recommended setup

```
 Mac (office) ─┐
 Laptop 1 ─────┼── Tailscale (WireGuard) ──► VPS: tailscale serve :443 (HTTPS)
 Laptop 2 ─────┘                                  └─► cadenze-sync on 127.0.0.1:8787
                                                        ├─ sync.db   (change log, SQLite)
                                                        └─ blobs/    (encrypted files)
 Public interface of the VPS: nothing listening for Cadenze (firewall drops it)
```

- **Network:** Tailscale, which the VPS may already run. The sync service binds to `127.0.0.1` only. `tailscale serve` publishes it on the tailnet as `https://<vps-name>.<tailnet>.ts.net`, with a real TLS certificate that Tailscale issues and renews.
- **Firewall:** the VPS's public interface allows nothing for Cadenze, and ideally only SSH, or not even SSH if the user is comfortable administering it over Tailscale.
- **Tailnet ACL:** only the user's Cadenze devices (for example, tagged `tag:cadenze`) may reach the server on port 443.

### Why not knockd

knockd hides a port until a client "knocks" on a secret sequence of closed ports, then opens it for that client's IP. It does hide the server, but:

- The knock sequence travels in the clear and can be replayed by anyone who sees it. That includes hotel and conference Wi-Fi, which is where laptops are on the road.
- After the knock, the port is open to that IP, so everyone behind the same NAT gets in too.
- It adds a moving part (knock, wait, connect, close) to every sync, on every device.

Binding the service to Tailscale gives a stronger version of the same property: the port doesn't exist on the internet at all, and reaching it needs a device key that WireGuard checks cryptographically.

If a public path is ever needed (for a device that can't run Tailscale), use **fwknop** (Single Packet Authorization) instead of knockd. fwknop sends one encrypted, signed packet that can't be replayed. Even then, the per-device token below still applies. This is not planned for version 1.

## 4. What syncs

| Data | Syncs | Notes |
|---|---|---|
| Customers, contacts, series, people and roles, distribution, teams | Yes | Rows, merged by UUID |
| Meetings, roll call, tasks, assignees, updates, notes, decisions, links | Yes | |
| Minutes report records and send history | Yes | So "resend to who missed it" works from any device |
| Minutes PDFs | Yes, as files | Small. Downloaded right away |
| Transcripts and AI summaries | Yes | They're columns on the meeting |
| Recordings (Opus audio) | **No** (decided 2026-12-24) | Each stays on the device that recorded it. The transcript syncs, so the meeting's text is complete everywhere |
| Settings (`settings.json`) | No, for version 1 | Per device. Possibly "Your company" and email templates later |
| API keys, SMTP password (keychain) | **Never** | |
| Whisper models, backups, backup folders | No | Per device |

## 5. How a change travels

### On each device

- **Outbox:** a new migration adds a `sync_outbox` table, plus SQLite triggers on every synced table that record `(table, row id)` whenever a row is inserted, updated or soft-deleted. Triggers catch every write path (commands, import, merge, migrations) without touching the domain code.
- **Cursor:** a `sync_state` table holds this device's ID, the last server change number it has applied, and status.

### Push

The device reads its outbox and loads each row's current values (the same JSON shape the `.cadenze` bundle uses). It encrypts each row, then sends them in batches:

```
POST /v1/changes
{ "device": "<id>", "schema": 15,
  "changes": [ { "client_change_id": "<uuid>", "table": "task", "row_id": "<uuid>",
                 "nonce": "...", "ciphertext": "..." } ] }
→ { "accepted": [ { "client_change_id": "...", "seq": 10423 } ] }
```

- The server gives each change the next number (`seq`) and stores it. `client_change_id` makes a retry harmless: if it's already stored, the existing `seq` comes back.
- The outbox entry is cleared only after the server acknowledges it.

### Pull

```
GET /v1/changes?since=10400&limit=500
→ { "changes": [ { "seq": 10401, "device": "...", "table": "...", "row_id": "...",
                   "schema": 15, "nonce": "...", "ciphertext": "..." } ],
    "more": false }
```

- The device decrypts each change and applies it with the bundle merge rules (section 6), all in one transaction, then advances its cursor.
- Changes this device sent itself are skipped.
- Rows from a newer schema than this app understands are held back, with a prompt to update Cadenze on this device. The device doesn't advance past them.

`table` and `row_id` stay unencrypted so the server can compact the log (keep only the latest change per row once every device has passed it). They're UUIDs and table names, with no customer content. Encrypting them too is possible, at the cost of compaction.

### When it runs

- At launch.
- Every few minutes while the app is open.
- A few seconds after a change, debounced.
- When a meeting stops.

Sync never runs inside an editing transaction. The UI shows a small status: synced, syncing, offline, or a problem.

## 6. Merging and conflicts

**Rows:** a row from another device is inserted if it's new. If it already exists, the newer `updated_at` wins. Soft deletes (`deleted_at`) propagate like any other change. These are exactly the `.cadenze` import rules.

- **Single user means few real conflicts:** a conflict needs the same row edited on two devices before they sync. Last-writer-wins is acceptable, and quietly applied, like "Take theirs for all".
- **Clock safety:** `updated_at` comes from the device clock. Macs keep time via NTP, but to be safe the app never lets a row's `updated_at` go backwards. An edit stamps `max(now, previous updated_at + 1 ms)`.
- **Losing edits:** a row that loses is kept in a small local `sync_conflicts` log for 30 days. If something seems lost, it can be found there and restored with one click. Version 1 can ship the log without a UI for it.

**Task keys** (`ACME-0043`): keys are per customer and come from `task_seq`, which is unique per customer. Two devices offline at the same time can both create `ACME-0043`.

- **Rule:** the task with the lower UUID (UUIDv7, so in practice the earlier one) keeps the number.
- **The other task's own device re-numbers it,** to the next free number there, using the existing bundle re-key code. It then pushes the change like any edit and tells the user "ACME-0043 on this Mac is now ACME-0047".
- **Another device that receives the losing task before the re-numbered version** holds it in a pending queue (it can't insert it, because the number is taken). It applies the task when the re-number arrives.

So every device ends up with the same keys, and only the device that created a task ever changes its key.

**A meeting running on two devices at once:** avoid it rather than merge it. When a device starts a meeting, the change shows on the others as "In progress on <device name>", and pressing Start there asks first. Roll call and entries from both would still merge correctly row by row, but recording should run on one device only.

## 7. Files (PDFs and recordings)

- Files are stored on the server by the SHA-256 of their contents, encrypted on the device first:
  - `PUT /v1/blobs/<sha256>`, which is idempotent: an existing blob returns 200 straight away.
  - `GET /v1/blobs/<sha256>`
- Rows refer to files by relative path, as now. Each synced row that has a file also carries the file's hash, so the device knows what to fetch.
- **Upload:** files go up after their row. A minutes PDF that hasn't arrived yet shows "Downloading…".
- **Recordings don't sync** (decided 2026-12-24). Other devices show "Recorded on <device>" where the audio would be; the transcript and summary are there as usual.

## 8. Encryption

The VPS is someone else's computer, and the data is customer meeting content, so the server only ever sees ciphertext.

- **Sync key:** one random 256-bit key, made on the first device that turns sync on. It's stored in the keychain, never on the server.
- **Cipher:** XChaCha20-Poly1305 for each row and file, with a fresh random nonce each time. The associated data binds the ciphertext to its table, row ID and schema, so a change can't be moved to another row.
- **Adding a device:** the first device shows a pairing phrase holding the sync key: 55 base32 characters in groups of five, with a checksum that catches typos. The new device pastes or types it (a QR code can come with the screens). It isn't sent over the network.
- **Lost key:** if every device and the phrase are lost, the server copy is unreadable. That's by design. Each device still has its local database and backups.
- **Rotating the key** (for example, after losing a laptop): make a new key, re-upload everything from one device, and pair the others again. Version 1 can make this a documented manual step.

## 9. Authentication and devices

Two layers, both required:

1. **The network:** only devices in the user's tailnet that the ACL allows can reach the server at all.
2. **A per-device token:**
   - `cadenze-sync add-device "<device name>"` on the server prints a one-time code.
   - The app trades the code for a long-lived token (`POST /v1/devices/enroll`) and stores the token in the keychain.
   - Every request carries `Authorization: Bearer <token>`. The server stores only a hash of it.
   - `cadenze-sync devices` lists devices and when each last synced. `cadenze-sync revoke <device>` cuts one off.

`tailscale serve` also passes the caller's Tailscale identity in a request header. The server can check that it matches the device the token was issued to, which costs nothing.

A stolen laptop is covered by: revoking its token, removing it from the tailnet, FileVault on the laptop itself, and rotating the key if the laptop was unlocked.

## 10. Turning sync on (first run)

**First device**, the one with the real data:
1. Settings → Sync → **Set up sync**: enter the server address and the enrolment code.
2. Cadenze makes the sync key and shows the pairing phrase. Keep it somewhere safe, such as a password manager.
3. It uploads everything: all rows, then PDFs, then recordings if that's turned on. Progress is shown. A local backup is taken first.

**Each other device:**
1. **Set up sync**, then **Join**: the server address, an enrolment code and the pairing phrase.
2. **If this device has no data:** it downloads everything.
3. **If it already has data** (an older copy, or sample data): Cadenze takes a backup, then shows the same review screen as importing a `.cadenze` bundle, listing what differs. After you confirm, the device's own rows are pushed and the server's are applied. Sample-data customers can be left out on this screen.

**Turning sync off** on a device keeps its local data and stops syncing. **Leave and erase server data** is a separate, explicit action.

## 11. The server

- **Program:** `cadenze-sync`, a single Rust binary built from this repository (a new `sync-server/` crate). It uses axum and SQLite: the user has one person's data, so SQLite is plenty.
- **Tables:**
  - `changes(seq, device_id, client_change_id unique, tbl, row_id, schema, nonce, ciphertext, received_at)`
  - `devices(id, name, token_hash, created_at, last_seen_at, revoked_at)`
  - `blobs(sha256, size, created_at)`, with the files in `blobs/`
- **Endpoints:**
  - `POST /v1/devices/enroll`
  - `GET /v1/changes`, `POST /v1/changes`
  - `PUT/GET /v1/blobs/:sha`
  - `GET /v1/health`
- **Compaction:** a nightly job drops changes that a newer change to the same row has superseded, once every non-revoked device's cursor is past them. The server keeps every file: it can't read the rows, so it can't tell which files are still referred to. Minutes PDFs are small, so this is fine for one person.
- **Deploy:** a hardened systemd unit running as its own `cadenze-sync` user, with the data in `/var/lib/cadenze-sync`. Then `tailscale serve --bg 8787`. Step by step: `sync-server/README.md`.
- **Server backups:** optional. Every Mac holds the full data, and the server copy is encrypted. A nightly copy of `sync.db` and `blobs/` to anywhere is harmless.
- **Size:** a few hundred megabytes without recordings. Opus recordings run about 10 MB per meeting hour.

## 12. Later: sharing with other people

Sharing customers with an account manager doesn't fit one sync key and one person's server as-is. The design leaves room for it:

- **Per-customer keys** in place of one global key. Sharing a customer means sharing that customer's key with the other person's devices, wrapped with their public key.
- **A `customer_id`** on each change (encrypted, or as an opaque tag), so the server can send each person only what they're allowed to see.
- **Users with identity,** probably the company's SSO, where a company server hosts it.
- **Task keys and real conflicts** between two people need the review screen, not silent last-writer-wins.

None of this changes the version 1 wire format beyond adding fields, so version 1 isn't wasted work.

## 13. Risks and open questions

1. **Where customer data may live.** ~~Open~~ **Settled for the first user:** their data may live on their own server, and every device they plan to use is already on their tailnet. Anyone else running this should check their employer's data-handling policy before syncing work meetings to a personal server, and whether a work laptop may join a personal tailnet.
2. **Recordings:** ~~Open~~ **Decided 2026-12-24: transcripts only, no recordings.**
3. **Settings:** for now they don't sync (decided 2026-12-24). Later: should "Your company", the minutes email templates and the AI provider choice (not the keys) sync? The suggestion is to add a small synced settings subset in version 1.1.
4. **Updates across devices:** devices on different Cadenze versions sync only while their schema matches or is older. A device that's behind is asked to update. In practice the in-app updater keeps them close.
5. **Clock skew beyond NTP:** covered by the monotonic `updated_at` rule. A hybrid logical clock is the fallback if it's ever a problem.

## 14. Plan

| Phase | What | Rough size |
|---|---|---|
| 0 | Settle the remaining open questions (recordings, synced settings) | A conversation |
| 1 | Outbox triggers, `sync_state`, monotonic `updated_at`, row serialization shared with bundles | 1 session |
| 2 | `cadenze-sync` server: enrol, changes, blobs, CLI, systemd and Tailscale setup notes, tests | 1–2 sessions |
| 3 | Client sync engine: push, pull, apply with merge, task re-key rule, pending queue, encryption, pairing | 2 sessions |
| 4 | Settings → Sync screens, status indicator, first-run and join-with-existing-data review, "in progress on another device" | 1 session |
| 5 | Files: minutes PDFs (recordings don't sync) | 1 session |
| 6 | Hardening: two-device end-to-end tests (two app instances with an in-process server), offline and retry, a revoked device, schema mismatch | 1 session |

Each phase ships behind the Sync setting, which stays off by default, so releases can continue while sync is built.

**Tests:**
- Merge and re-key rules as unit tests, extending the bundle tests.
- A test that runs the server in-process with two client databases syncing through it, including both offline at once, creating colliding task keys, then syncing.
- Playwright for the setup and join screens.

## 15. Phase 1 as built

- **Migration 0015:** `sync_state` (one row: device ID, on/off, `applying`, cursor) and `sync_outbox` (table, row ID, version).
- **Three triggers per data table:**
  - `<table>_sync_insert` and `<table>_sync_update` queue the row while sync is on.
  - `<table>_stamp` moves `updated_at` to `max(now, old + 1 ms)` whenever an update would leave it the same or earlier.
  - All three are skipped while `applying = 1`. That flag is only ever set inside the transaction that applies another device's rows (`sync::begin_applying` / `finish_applying`), so other connections never see it. `db::open` clears a stuck flag.
- **`src/rows.rs`:** the table list and the code that reads and writes whole rows as JSON, shared by bundles and sync. Tests fail if a table is added without being listed or without its triggers.
- **`src/sync.rs`:** `state`, `enable` (queues every existing row), `disable`, `pending` (parents before children), `acknowledge` (keeps rows changed again meanwhile), and the applying guard. No UI and no network yet.
- **For later phases:**
  - Restoring a backup replaces `sync_state` and `sync_outbox` along with the data. Phase 4 should treat a restore on a synced device like joining with existing data.
  - A future migration that rewrites rows will stamp them, and queue them if sync is on, unless it sets `applying` around the rewrite.

## 16. Phase 2 as built

- **`sync-server/`**: a separate crate (axum, SQLite) building one binary, `cadenze-sync`, with the commands `serve`, `add-device`, `devices`, `revoke` and `compact`.
- **Endpoints** as in section 11. Details:
  - A pull leaves out the asking device's own changes. It returns `next_since` (the last change number looked at), which the device stores as its cursor.
  - Asking for changes after N records that the device has applied up to N. Compaction uses that.
  - A retried push gets its original change numbers back. A change ID that belongs to another device is refused with 409, so nothing about it is revealed.
  - Push batches are limited to 500 changes of 2 MB each, and files to 64 MB.
- **Enrolment codes:** 12 characters from an alphabet without look-alike characters (shown as `XXXX-XXXX-XXXX`, case and dashes ignored). They're stored hashed, work once, and expire after 24 hours.
- **Tokens:** `cz_` plus 64 hex characters. They're stored as SHA-256 hashes.
- **The Tailscale login** seen at enrolment is recorded. Later requests that carry a different login are refused with 403.
- **`serve` refuses an address reachable from the internet** unless given `--public`. Allowed without it: 127.0.0.1, ::1, and Tailscale's 100.64.0.0/10 and fd7a:115c:a1e0::/48.
- **Tested:** 12 server tests, plus a run of the real binary over HTTP. CI runs the server's fmt, clippy and tests on Linux. The systemd unit hasn't run on a real server yet.

## 17. Phase 3 as built

- **`src/sync/crypto.rs`:** XChaCha20-Poly1305 (`chacha20poly1305` crate), with a 24-byte random nonce for each seal.
  - Associated data: `cadenze-sync v1 / row / table / row id / schema`, or `… / file / sha256`.
  - Pairing phrase: base32 of the key plus 2 checksum bytes. Case, spaces, dashes and the look-alikes 0/O, 1/I and 8/B are forgiven.
  - In the keychain, the key is stored as base64.
- **`src/sync/client.rs`:** HTTPS to the server. A bare name gets `https://`. Plain `http://` is refused except to localhost.
- **`src/sync/engine.rs`:** one round is pull, then push.
  - **Pull:** pages of 500, one transaction each. Each page writes its rows, retries held rows, holds rows whose parent is missing (found with `pragma_foreign_key_check`), then moves the cursor.
  - **Newer schema:** a change from a newer schema stops the pull just before it and sets `needs_update`.
  - **Push:** sends the outbox in batches and acknowledges each batch.
  - **Outcome:** recorded in `sync_state` (`last_sync_at` or `last_error`).
- **Clashes:** the lower id keeps the key, and the device whose row lost fixes it as a local change, which then syncs:
  - **Tasks** (`task_seq` and `task_key`): the local task gets the next free number.
  - **Minutes versions:** the local report gets the next version.
  - **Duplicate links** (the same person added to a series on two devices): the losing link is soft-deleted.
  - **When the incoming row loses,** it's held (or, for a link, merged away) until its device fixes it.
  - **Other clashes** (the same contact email or customer short code created on two devices offline) are held. Phase 4 shows held rows so they can be sorted out by hand.
- **`set_up` and `join`** (`src/sync/mod.rs`) enrol with the server and turn sync on. They return the token and key for the caller to keep in the keychain. `join` checks the phrase against data already on the server before turning anything on.
- **Tested** with devices syncing through the real server over HTTP (`src/sync/two_devices.rs`):
  - a second device gets everything, and edits and deletes flow both ways
  - the server stores only ciphertext
  - an offline task-key clash resolves in either sync order
  - a duplicate link merges
  - a child arriving before its parent waits for it
  - a wrong phrase is refused
  - a newer schema waits for an update
  - a revoked device is told so

## 18. Phase 4 as built

- **Settings → Sync** (`src/lib/forms/SyncSettings.svelte`):
  - When off: **Set up on this Mac** or **Join from another Mac**, with the server address, one-time code and, for joining, the pairing phrase. Joining warns when the Mac already has customers, and backs it up first.
  - When on: server, device name, last sync, changes waiting, the last error, **Sync now**, **Show pairing phrase**, **Turn off sync…**, and the held rows, each with **Discard**.
- **`src/sync/service.rs`:** the device token and sync key in the system keychain (`sync:token`, `sync:key`), cached in memory once read. A round runs 3 s after launch, then every minute and after a meeting stops, one at a time.
- **Status:** a line in the sidebar (Synced 2 min ago, Syncing…, Sync problem, N waiting). The frontend polls `sync_status`. When a round wrote other devices' changes, it refreshes the sidebar and reloads an open meeting, unless that meeting runs here or the cursor is in a field.
- **Join with existing data:** merges by the usual rules after an automatic backup, instead of the review screen planned in section 10. The clash rules cover what that screen would have shown, and the rows they can't settle are listed as held.
- **"Running on another Mac":** migration 0017 adds `meeting_here`, a table that isn't synced, recording the meetings started on this device (kept by triggers on `meeting.status`).
  - Closing or relaunching the app only stops meetings started here.
  - Only those block starting another meeting.
  - The idle guard ignores the others.
  - Such a meeting shows a badge, and Record is off for it. Stop still works and ends it everywhere.
- **Restore:** after a restore on a synced device, `sync::after_restore` resets the cursor, queues every row again and sets `include_own`. The next pull then asks the server for this device's own changes too (`?own=true`), so it converges with the others instead of keeping older copies.
- **Turning sync on** again resets the cursor. Turning it off clears the outbox, the held rows and the keychain items.
- **Install script:** `sync-server/deploy/install.sh` builds the server on Debian or Ubuntu with its own Rust in `/opt/cadenze-sync`, installs the service, runs `tailscale serve`, and with `--firewall` sets up ufw. It's safe to rerun to update.
- **Tests:**
  - Rust: a meeting running on another device; restore catch-up; the service with an in-memory vault.
  - Playwright: the bridge runs a real server; set up, phrase, sync, turn off; validation errors.

## 19. Phase 5 as built

- **Migration 0018:**
  - `minutes_report.pdf_sha256` syncs with the row.
  - `sync_files_sent`, not synced, records which files this device has uploaded (or downloaded, so they're on the server already).
- **A round** (`src/sync/files.rs`) is now: pull, then hash any unhashed PDFs here (a local change, so the row goes out with its hash), then upload unsent PDFs, then push rows, then download PDFs that rows point at and that aren't here. A PDF is always on the server before the row that names it reaches another device, except for rows synced before this phase.
- **Blob names** are a keyed hash of the PDF's SHA-256 (`SyncKey::blob_name`), so the server can't recognise a file it has seen elsewhere.
  - The blob is a 24-byte nonce followed by XChaCha20-Poly1305 ciphertext, with associated data `… / file / sha256`.
  - The download is checked against the hash before it's written, through a temporary file and a rename.
- **Paths** in synced rows must be plain relative paths inside the profile (`files::safe_path`); anything else is skipped.
- **Screens:**
  - A minutes version whose PDF hasn't arrived says it's on its way, and hides Open, Show in Finder and Send.
  - A recording made on another Mac shows "Recorded on another Mac", with no Transcribe or playback.
  - The versions list refreshes when files arrive.
- **Not done (phase 6):** removing blobs from the server that no row needs any more.

## 20. Phase 6 as built

- **Offline is not a fault.** A server that can't be reached (no network, Tailscale off, or `tailscale serve` answering 502–504) is `AppError::Offline`.
  - It isn't stored as `last_error`.
  - The sidebar says *Offline · changes wait*.
  - Nothing queued is lost, and the cursor doesn't move (tested).
- **Back-off:** after failed rounds in a row, the wait doubles from 1 minute, up to 5 minutes when offline and 15 for other trouble.
  - Focusing the window asks for a round at once, at most twice a minute. That covers a laptop being opened, since the timer doesn't run during sleep.
  - A meeting's Stop and **Sync now** also run one at once.
- **Push size:** pushes are split at 8 MB of ciphertext per request, below the server's 64 MB limit.
  - A row the server would refuse (over 2 MB sealed, roughly a transcript of 1.5 MB or more) is left out and reported, instead of blocking the rows behind it.
- **A removed device** (401) is told to turn sync off and join again with a new code.
- **Locks:** a sync page is one short transaction. The app's 5-second busy timeout covers edits made while it runs.
- **Keychain across updates:** macOS lets an app that's signed with the same Developer ID keep reading the items it made, so the sign-in survives in-app updates, as the AI keys already do. If an item ever goes missing, Settings → Sync says so and joining again fixes it.
- **Not done, on purpose:** removing old blobs from the server. Only devices can tell which files are still needed (rows are encrypted), and a mistake would delete minutes. One person's PDFs come to a few megabytes a year. Revisit if that changes.
- **Tests added:**
  - an offline round
  - the service backing off and recovering
  - long transcripts split across requests, with an oversized one left out
  - the back-off timings

## 21. Decisions to record when this is approved

- Local-first sync, not a hosted database.
- Tailscale-only server, not knockd. fwknop if a public path is ever needed.
- End-to-end encryption, with the server storing ciphertext only.
- Last-writer-wins per row for one person, with a local conflict log.
- The task-key rule: the lower UUID keeps the number, and the owning device re-numbers.
