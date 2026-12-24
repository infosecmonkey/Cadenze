# Cadenze: Project Brief for Claude Code

This file is the source of truth for the Cadenze app (called FortiMeeting until December 2026). Read it fully before writing code. When a requirement here is ambiguous, ask before building. When you make a design decision not covered here, record it in `docs/DECISIONS.md`.

## 1. What we are building

Cadenze is a cross-platform desktop app (macOS first, then Windows and Linux) that a Systems Engineer (or anyone who runs customer meetings) uses to run recurring and one-off customer meetings. It tracks customers, contacts, meeting series, individual meetings, tasks, notes and decisions, records and transcribes audio, and produces a clean PDF of the minutes after each meeting.

Primary user: one SE running many meetings across many customers. Data lives locally. Sharing happens through export/import bundles, not a server.

## 2. Tech stack (do not change without asking)

| Layer | Choice | Notes |
|---|---|---|
| Shell | Tauri 2 | Standalone app with its own repo; shares no code with other projects |
| Backend | Rust (stable) | All business logic, storage, export, audio, PDF |
| Frontend | Svelte 5 + TypeScript + Vite | Tailwind CSS for styling |
| Database | SQLite via `sqlx` (migrations in `src-tauri/migrations`) | One DB file per user profile |
| IDs | UUID v7 for every row | Needed for merge on import |
| Audio capture | `cpal` (mic) | System audio is phase 4, see section 9 |
| Transcription | `whisper-rs` (local, whisper.cpp) with model download on first use | Pluggable so a cloud provider can be swapped in |
| AI summary | Provider trait with implementations for Anthropic (Claude), OpenAI, Google Gemini, and Ollama (local) | API keys stored in OS keychain via `keyring` crate, never in the DB |
| PDF | Typst (`typst` crate) rendering from a template | Fallback: HTML template printed via the webview |
| Email | `lettre` (SMTP) plus an "Open in mail client" option that saves the PDF and opens a draft | |
| CSV | `csv` crate with `serde` | |
| Sync (optional) | `chacha20poly1305` for end-to-end encryption; `reqwest` to the `cadenze-sync` server in `sync-server/` (axum + SQLite) | See `docs/design/sync.md` |
| Tests | `cargo test` for Rust, Vitest for frontend, Playwright for a few end-to-end flows | |

## 3. Data model

All tables have: `id` (UUID v7, primary key), `created_at`, `updated_at` (UTC ISO 8601), `deleted_at` (nullable, soft delete so merges can propagate deletions).

### Customer
- `name`, `short_code` (e.g. `ACME`, used in task IDs), `notes`

### Contact
- `customer_id` (the account this contact belongs to). Nullable: a contact with no customer is **shared with all customers** (e.g. the SE and their account manager) and appears on every customer's contact page. Only Internal and Partner contacts can be shared; Customer-team contacts always belong to one customer.
- `team`: enum `Customer | Internal | Partner`. Internal is your own side; Settings → Your company gives it a name for display.
- `organization` (company name, e.g. the partner's name)
- `full_name`, `title`, `email`, `phone`, `notes`
- A person can be reused across multiple series under the same customer.

### MeetingSeries
- `customer_id`, `name` (e.g. "Bi-Weekly Project Meeting", "Quarterly Business Review")
- `cadence`: enum `OneOff | Weekly | BiWeekly | Monthly | Quarterly | Custom`
- `goals` (markdown), `intent` (markdown)
- Stakeholders: many-to-many to Contact with a role (`Stakeholder | PointOfContact | Attendee`)
- `default_distribution`: many-to-many to Contact (who normally gets the minutes)
- `one_off` (bool): a one-off meeting's own series. A one-off meeting is a single meeting under a customer, not part of a series; it keeps a hidden series of one meeting so tasks, people and minutes work as usual, and can later be made a real series.

### Meeting (a single occurrence inside a series)
- `series_id`, `title`, `scheduled_at`
- `started_at`, `ended_at` (set by Start and Stop; auto-stopped on app close)
- `audio_path` (nullable), `transcript` (nullable), `ai_summary` (nullable, editable), `summary_provider`
- `status`: `Planned | InProgress | Completed`

### RollCall
- `meeting_id`, `contact_id`, `present` (bool), `checked_in_at` (timestamp)

### Task
- `series_id` (tasks belong to the series so they carry across meetings)
- `created_in_meeting_id`
- `task_key`: human-readable, auto-generated, unique per customer: `{short_code}-{seq}` (e.g. `ACME-0042`). Sequence is per customer and never reused.
- `title`, `description`
- `severity`: `Low | Medium | High | Critical`
- `criticality`: `Low | Medium | High | Critical`
- `status`: `Open | InProgress | Pending | Delayed | Closed`
- `due_date` (nullable). A task past its due date and not Closed displays as Delayed even if status was not changed manually.
- `percent_complete` (0 to 100, mirrors the latest update)
- Assignees: many-to-many to Contact with `is_primary`. Exactly one primary, zero or more secondaries.

### TaskUpdate
- `task_id`, `meeting_id` (the meeting where the update was given), `body`, `percent_complete` (optional), `created_at`
- Shown as a timestamped timeline under the task.

### Note
- `meeting_id`, `body` (free-form markdown). Informational only, not tied to a task.

### Decision
- `meeting_id`, `title`, `body`, `decided_by` (contacts, optional)
- Tagged tasks: many-to-many to Task.

### MinutesReport
- `meeting_id`, `pdf_path`, `generated_at`, `version` (regenerating creates a new version, old ones kept)

### Distribution
- `report_id`, `contact_id`, `sent_at`, `method` (`SMTP | MailClient | Manual`), `status`
- This is what lets the user resend last meeting's minutes to people who say they never got them.

## 4. App structure and screens

### Navigation (left sidebar tree)
```
Customers
  Customer-A
    Contacts
    Series: Quarterly Business Review
      Dashboard (gauges)
      Meetings
        2026-10-15
        2026-07-14
    Series: Bi-Weekly Engineering
      ...
```

### Series dashboard
- Gauges or donut/ring charts: Open, In Progress, Pending, Delayed, Closed task counts
- Trend sparkline of open vs closed across the last N meetings
- List of meetings with date, attendance count, and report status (generated / sent)

### Meeting workspace (the main screen during a meeting)
1. **Header**: series name, meeting date, big Start / Stop button, elapsed timer, record toggle.
2. **Roll call**: appears first when Start is pressed. Checklist of series contacts grouped by Customer, Internal (shown as your company), Partner. Each check stamps a time. "Add attendee" quick field.
3. **Unified feed**: one list containing open tasks carried over from previous meetings, plus new tasks, notes and decisions from this meeting. Each item shows a type badge.
4. **Filter bar**: toggle chips for Tasks, Notes, Decisions, plus status and assignee filters. Filters persist per series.
5. **Quick entry bar** at the bottom, keyboard first:
   - `T` then type: new task
   - `N`: new note
   - `D`: new decision
   - `U` on a selected task: add an update with % complete
6. **Task detail drawer**: description, assignees, severity, criticality, due date, status, update timeline.

### Keyboard requirements (hard requirement)
- Every form is fully usable with Tab / Shift+Tab / Enter / Esc. No action may require the mouse.
- Assignee picker is a type-ahead combobox: type a name, Enter sets primary, further entries become secondaries.
- `Cmd/Ctrl+K` opens a command palette for navigation and actions.
- `J` / `K` move the selection in the feed.
- Document every shortcut in a `?` help overlay.

### Look and feel
- Modern, clean, inviting. Light and dark themes following the OS.
- Generous spacing, clear type hierarchy, rounded cards, subtle motion.
- Color-coded badges for severity and status that remain legible for color-blind users (icon or text alongside color).

## 5. Minutes report (PDF)

Generated after Stop, editable before sending. Contents in this order:
1. Header: customer, series, meeting date, start and end time, duration
2. Attendees, grouped by Customer / Internal (your company) / Partner, with absent stakeholders listed separately
3. AI summary (marked as AI-generated, editable)
4. Decisions made
5. New tasks (key, title, primary and secondary owners, severity, criticality, due date)
6. Updated tasks (key, title, the updates given this meeting, current % complete, status)
7. Notes
8. Open items snapshot: counts matching the dashboard gauges

Rules:
- Clean, concise, professional. One-column layout, readable on a phone.
- File name: `{CustomerShort}_{SeriesName}_{YYYY-MM-DD}_Minutes_v{n}.pdf`
- Every generated PDF is stored and listed under the meeting so it can be resent later.
- Send dialog: pre-checks the series default distribution, lets the user add or remove anyone from the contact list, shows previous send history.

## 6. Audio, transcription and AI

- Recording is opt-in per meeting and shows a visible red indicator while active.
- On first record in a series, show a reminder that participants should be told the meeting is being recorded. (Florida and several other states require all-party consent.)
- Audio saved as compressed files (Opus or AAC) next to the DB, referenced by path.
- Transcription runs locally by default after Stop, in the background, with progress shown. User can cancel.
- Summarization options: run now or later; choose provider per run; prompt template stored in settings and editable.
- The summary prompt receives the transcript plus the structured items (tasks, decisions, notes) so the summary matches what was captured manually.
- Nothing is sent to a cloud provider unless the user picked a cloud provider for that run.

## 7. Import, export, backup

### CSV import (per series or per meeting)
- Templates downloadable from the app for Tasks and Notes.
- Task columns: `title, description, severity, criticality, status, due_date, primary_assignee_email, secondary_assignee_emails (semicolon separated), percent_complete`
- Assignees are matched by email. Unmatched emails show a review screen to create or map the contact.
- Preview with validation errors before anything is written.

### Series handoff export / import
- Export a series (or a whole customer) as a `.cadenze` bundle (`.fmeet` from FortiMeeting still imports): a zip containing `manifest.json` (schema version, exported_by, exported_at), JSON for every related row including contacts, and the PDFs and optionally the audio.
- Import merges by UUID:
  - Row not present: insert.
  - Row present: newer `updated_at` wins by default.
  - Show a conflict review screen listing every row where the incoming version differs, with "Keep mine", "Take theirs", and "Take theirs for all".
  - Task keys are preserved from the bundle. If a key collides with a different task, the incoming one is re-keyed and the change is shown.
- This must let a colleague take over a series and have all history, contacts and reports.

### Backup
- Settings list one or more backup targets, each just a folder path (local, Dropbox folder, iCloud Drive folder, OneDrive, NAS).
- Backup = a consistent SQLite snapshot (use the SQLite backup API, not a raw file copy) plus the media folder, written as a timestamped zip.
- Triggers: on meeting Stop, on app close, and on a schedule. Keep the last N backups (configurable).
- Restore from backup screen.

## 8. Reliability rules

- Autosave every edit immediately. No Save buttons inside the meeting workspace.
- If the app closes during a meeting, `ended_at` is set and recording is finalized. On next launch, offer to resume.
- Schema changes only through numbered migrations. Never edit an applied migration.
- Never lose data on import: take an automatic backup before every import.

## 9. Build phases

Build in this order. Finish each phase, with tests passing, before starting the next. At the end of each phase, give a short summary and the commands to run it.

**Phase 1: Foundation**
Tauri 2 + Svelte scaffold, SQLite with migrations, Customer / Contact / Series / Meeting CRUD, sidebar tree, light/dark theme.

**Phase 2: Meeting workspace**
Start/Stop with timer, roll call, tasks with auto keys, assignees (primary + secondaries), task updates with % complete, notes, decisions with tagged tasks, unified feed with filters, full keyboard flow, command palette.

**Phase 3: Reports and dashboard**
Series dashboard gauges, PDF minutes with Typst, report versions, send via SMTP or mail client, distribution history and resend.

**Phase 4: Import, export, backup**
CSV templates and import with preview, `.cadenze` export/import with conflict review, backup targets and restore.

**Phase 5: Audio and AI**
Mic recording, local Whisper transcription, provider trait with Claude / OpenAI / Gemini / Ollama, keychain storage for keys, summary into the report.
Stretch: capture system audio on macOS through ScreenCaptureKit so Teams/Zoom remote voices are recorded without a loopback driver.

**Phase 6: Polish and packaging**
Signed and notarized macOS build, Windows and Linux builds, first-run onboarding, sample data generator.

## 10. Working rules for Claude Code

- Run `cargo fmt`, `cargo clippy -- -D warnings`, and the frontend lint before calling a step done.
- Keep Tauri commands thin; business logic lives in plain Rust modules with unit tests.
- Write a migration and a test for every new table. Add it to `rows::TABLES` and give it the three sync triggers (`_sync_insert`, `_sync_update`, `_stamp`, as in `0015_sync.sql`); tests fail otherwise.
- Use realistic but fake sample data (no real customer names) in fixtures.
- Do not add a network dependency to core features. The app must work fully offline except optional cloud AI and SMTP.
- Ask before adding a major dependency not listed in section 2.
- Keep `docs/DECISIONS.md` and a `README.md` with setup and run instructions current.
