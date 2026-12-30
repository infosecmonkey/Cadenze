# Design decisions

Decisions not covered by `CLAUDE.md`, newest phase last.

## Phase 1: Foundation (2026-10-29)

### Versions
- **Tauri pinned to 2.x** (`tauri = "2.12"`). crates.io's latest is 3.0 alpha; the brief says Tauri 2.
- **TypeScript pinned to ~6.0.** TS 7 is out, but typescript-eslint (`<6.1`) and svelte-check (`^5 || ^6`) don't support it yet.
- **sqlx 0.9**, features `runtime-tokio`, `sqlite` (bundled), `migrate`, `macros`, `derive`. No compile-time-checked `query!` macros, so builds don't need `DATABASE_URL` or an offline cache.
- **Plain Svelte 5 + Vite, no SvelteKit.** It's a single window app, so a typed `Route` union in `src/lib/tree.ts` is enough routing.
- **Tailwind v4** through `@tailwindcss/vite`, with no `tailwind.config`.

### Small dependencies added (not in section 2)
- `chrono` for parsing and formatting timestamps, `thiserror` for the error enum, `tokio` (dev only) for async tests. They're small and widely used.
- Icons are hand-written inline SVGs (`Icon.svelte`). I skipped an icon library to avoid a dependency.

### Storage
- **IDs and timestamps are stored as TEXT.** UUIDs are hyphenated strings. Timestamps are always `YYYY-MM-DDTHH:MM:SS.sssZ` (UTC, milliseconds), so comparing the strings gives the same order as comparing the times. Phase 4's "newer `updated_at` wins" merge relies on this.
- **Enums are TEXT with a `CHECK` constraint** and use the same PascalCase names in SQL, Rust and JSON (e.g. `BiWeekly`).
- **Optional text fields are `NOT NULL DEFAULT ''`**, not nullable, which keeps the UI code simple. Nullable is kept where the brief makes "not set" meaningful (`deleted_at`, meeting `started_at`, `transcript`, ...).
- **JSON field names are snake_case.** They match the DB and will be reused for `.fmeet` export.
- **Uniqueness only applies to live rows** (partial indexes `WHERE deleted_at IS NULL`):
  - customer `short_code` is unique globally
  - contact email is unique per customer, case-insensitive (CSV import matches assignees by email)
  - a contact appears once per series in stakeholders and once in distribution
- **Soft deletes cascade.** Deleting a customer soft-deletes its contacts, series, meetings and series links. Deleting a series soft-deletes its meetings and links. Deleting a contact removes its series links. Every affected row gets `deleted_at` and a new `updated_at`, so merges can propagate the deletion.
- **Link tables are diffed, not rewritten.** `set_stakeholders` / `set_distribution` leave unchanged rows alone (same id and `updated_at`), soft-delete removed ones, and revive the old row when a contact is re-added. This avoids false conflicts on merge.
- **One stakeholder role per contact per series.** The brief lists three roles but doesn't say whether a contact can hold several. One role keeps the roll call simple. Revisit in Phase 2 if needed.
- **Profile location:** `<app data dir>/profiles/default/fortimeeting.db`. `FORTIMEETING_DATA_DIR` overrides it for testing. SQLite runs in WAL mode, and the pool is closed on exit to checkpoint the WAL.

### Behaviour defaults
- A blank contact organization defaults to the customer name (team Customer) or "Fortinet" (team Fortinet).
- A blank meeting title defaults to the series name.
- The customer short code is suggested from the name as you type, and editable until the customer has tasks (see Phase 2).

### UI
- Theme follows the OS via `prefers-color-scheme`. All colors are semantic tokens defined once in `src/app.css`.
- Forms are native `<dialog>` modals: focus is trapped, Esc cancels, Enter submits from single-line fields, and Cmd/Ctrl+Enter submits from anywhere. Confirm dialogs focus Cancel first.
- The sidebar implements the WAI-ARIA tree pattern: roving tabindex, arrow keys, Home/End, Enter/Space. Which branches are open is saved in `localStorage` (a convenience only; it's safe to lose).
- Team and status badges always show a glyph and text next to the color.
- Goals and intent are edited as Markdown and shown as plain pre-wrapped text. Rendering needs a Markdown library, so I'll ask before adding one.
- Phase 1 forms use modals with a Save button. The "autosave, no Save buttons" rule applies to the meeting workspace in Phase 2.

## Phase 2: Meeting workspace (2026-10-29)

Two questions from Phase 1 got no answer, so I used the safer default for each. Both are easy to change.
- **The short code locks once a customer has tasks.** Every task key embeds it (`ACME-0042`). Changing it then is rejected with a clear message.
- **Still no Markdown library.** Notes, goals and decision details are stored as Markdown but shown as plain text with line breaks.

### Data
- **Task keys:** `{short_code}-{seq:04}` (5+ digits after 9999).
  - The sequence is `MAX(task_seq) + 1` over all of the customer's tasks, deleted ones included, so a key is never reused.
  - Unique indexes on `(customer_id, task_key)` and `(customer_id, task_seq)` cover all rows, not just live ones. A concurrent insert that loses the race retries.
  - `customer_id` is copied onto `task` from its series so the per-customer index is possible. Series never change customer.
- **Assignees:** a task may have **zero** assignees, so a quick `T` entry doesn't need one. Otherwise it has exactly one primary, enforced by a partial unique index. When assignees change, demotions run before promotions so swapping the primary never trips the index.
- **"Delayed" is computed**, never stored. If the due date is before today (local time) and the task isn't Closed, it shows as Delayed. The backend sends `effective_status`, and filters use it.
- **Percent complete** reflects the latest update that gave a percentage. Deleting that update (or the meeting it was given in) falls back to the previous one, or to 0.
- **Feed contents:** every non-closed task in the series, plus tasks created, updated, or changed during this meeting. A task closed mid-meeting therefore stays visible. Tasks created in a *later-scheduled* meeting are left out, so an old meeting looks like it did at the time.
- **Lifecycle:**
  - Only one meeting can run at a time.
  - **Stop** sets `ended_at`. **Resume** (Start on a completed meeting) keeps the original `started_at`, so the duration covers the whole meeting.
  - **On app exit,** a running meeting is stopped and flagged (`meeting.auto_stopped`).
  - **On launch,** a meeting still marked running means the app crashed. It's stopped with `ended_at` set to the last thing recorded in it, then flagged.
  - The next launch offers to resume. Closing the prompt keeps the meeting stopped and clears the flag.
- **Roll call:** the list is the series stakeholders plus anyone checked in. Checking someone stamps `checked_in_at`, and unchecking clears it. "Add attendee" also adds the person to the series as an Attendee, so they show up next time. It can create a new contact on the spot.
- **Deleting things:**
  - Deleting a contact keeps their roll-call entries, task assignments and decision attributions, shown as "(removed)", so history stays readable. The workspace loads deleted contacts only to resolve those names.
  - Deleting a meeting soft-deletes everything recorded in it (roll call, notes, decisions, updates). Tasks created in it stay with the series.
  - Deleting a series or customer cascades through all of it. The cascades live in `domain/cascade.rs`, and link tables share `domain/links.rs`.

### UI
- **Everything autosaves.** Text fields save 600 ms after typing stops and again on blur or close. Selects and pickers save immediately. The drawer edits a local copy so a save coming back never overwrites what you're typing.
- **Shortcuts:**
  - **Single-key shortcuts** (`T N D U J K R`) don't fire while you're typing in a text field or while a dialog is open. They do fire with a checkbox focused, so `R` closes roll call right after check-in.
  - **Shortcut list:** every shortcut is listed in `src/lib/shortcuts.ts`, which the `?` overlay renders.
  - **Entry bar:** Enter saves and keeps the bar ready for the next item. Shift+Enter saves and opens the details drawer; in notes it inserts a new line instead.
- **Command palette** (`Cmd/Ctrl+K`):
  - jumps to any sidebar node
  - runs global actions
  - runs actions registered by the current view (the workspace adds Start/Stop, New task/note/decision, filters)
  - uses simple fuzzy matching (`src/lib/fuzzy.ts`)
- **Filters persist per series** in `localStorage`. They're a convenience; losing them is harmless. Status and owner filters apply to tasks only.
- **Tab order on macOS:** Safari and WKWebView skip buttons, links and checkboxes when tabbing unless macOS "Keyboard navigation" is on. `src/lib/tabbable.ts` gives those controls `tabindex="0"` so Tab works regardless. It has no effect on Chromium or WebKitGTK.
- **Record** shows as a disabled button until Phase 5.

### Tests
- **Playwright E2E** (`e2e/`) drives WebKit against the real domain code. Tauri's macOS webview can't be automated, so `src-tauri/examples/e2e_bridge.rs` (a Cargo *example*, never shipped, using only std plus existing dependencies) serves the domain functions over localhost HTTP. When `VITE_E2E_BRIDGE` is set, the frontend routes `invoke` there through Tauri's official `mockIPC`. That variable is only set by `playwright.config.ts`.
- **What E2E doesn't cover:** Tauri-only behavior, namely the exit/launch hooks (covered by Rust tests) and the real WKWebView Tab setting.

### Change after review: expandable feed items
- Every feed item expands in place, because the side drawer was too small for long histories.
  - **An expanded task** shows its description, owners, status, severity, criticality and due date, every update (newest first, with % and a "This meeting" marker), and the decisions that tag it.
  - **Notes and decisions** expand to their full text.
- **Indentation:** expanded content hangs from under the item's first line on a guide rail, and each update is a further-indented entry. That makes it obvious what belongs to which task.
- **Controls:**
  - **`E`:** toggles the selected item.
  - **`→` / `←`:** expand / collapse while the feed has focus.
  - **`Shift+E` or the "Expand all" button:** toggles everything.
  - **Chevron:** the mouse affordance.
- **What's remembered:** which items are expanded is kept for the open meeting only, not saved.

### Change after review: tagging decisions from either side
- **`D` with a task selected** pre-tags the new decision with that task. The entry bar says "Will tag ACME-0001". You can add more tasks in the decision's details.
- **The task panel has a "Decisions (this meeting)" picker** that links the task to any number of this meeting's decisions. It's one atomic backend call (`set_task_decisions`) that adds the task to a decision's tags without disturbing its other tags. Links to other meetings' decisions are left alone.
- **Only this meeting's decisions are offered**, because a decision belongs to the minutes of the meeting where it was made.

### Change after review: inline editing replaces the side drawer
- **Editing opens under the item**, across the full feed width, instead of in a 26rem side panel. `Enter`, a double-click, or Edit opens it. `Esc` or Done collapses it.
  - The task editor uses two columns: words (title, description, add update, timeline) on the left, fields (status, due, levels, assignees, decisions) on the right.
  - Only one editor is open at a time, and it still autosaves.
  - When the editor closes, the item returns to its previous expanded or collapsed state.
- **Focus:**
  - The feed only handles keys aimed at the list itself, so `j`, `k` and arrows typed in an editor are just text. Global keys like `Cmd+K` still work.
  - Opening a meeting puts focus on the feed, so `J` / `K` / `Enter` work right away. Before, focus could be left on the sidebar row, where Enter re-opened the meeting instead.
- **Accessibility trade-off:** the editor is a labelled region inside the selected listbox option. That isn't strict ARIA listbox content, but it keeps editing next to the item. A screen reader still announces it as "<key> editor" with labelled fields. If that becomes a problem, the feed can move to the ARIA `feed` pattern.

## Phase 3: Reports and dashboard (2026-10-29)

### Your choices
- **Mail client:** Outlook. "Open a draft" writes an `.eml` with `X-Unsent: 1` and the PDF attached, then opens it in the app named in Settings (default "Microsoft Outlook" on macOS). Outlook treats it as an editable, unsent draft. Apple Mail ignores that header.
- **tauri-plugin-opener** (official, 2.7) opens PDFs and drafts and reveals files in Finder. It's only called from Rust, so no JavaScript permissions were added.
- **US Letter** paper.

### Dependencies
- **New, from the brief's stack:**
  - `typst`, `typst-pdf`, `typst-kit` (embedded and system fonts) and `typst-layout`. The last is needed because Typst 0.15 doesn't re-export `PagedDocument`.
  - `lettre`, using rustls with the OS certificate store (`rustls-platform-verifier`), so corporate CAs work.
  - `keyring` v4.
- **Network use:** none, except when you send via SMTP.

### Data
- **Migration 0003:**
  - `minutes_report`: versions are never reused, so the unique index covers deleted rows. `pdf_path` is stored *relative to the profile folder*, so bundles and restores can move it.
  - `distribution`: one row per recipient per send, keeping the email address used at the time, plus `error` for failed SMTP sends.
- **`task.closed_at`:** set when a task becomes Closed and cleared when it reopens. The dashboard trend needs to know what was open at each past meeting, and only current status was stored before. Tasks closed before this migration take their last-changed time as the best estimate.
- **Deleting a meeting** soft-deletes its reports and send history too. PDF files stay on disk.

### Minutes
- **One data structure, two views.** `report/minutes.rs` builds `Minutes` from the same workspace data the meeting screen uses. The PDF template (`report/minutes.typ`) and the in-app preview both render it, in the brief's order.
  - Every value reaches Typst as JSON text, never as markup. A test feeds `# * $ @ [ ] _ \ <>` through.
  - Fonts: system Helvetica/Arial, falling back to bundled fonts. They're scanned once per run.
- **"New tasks" vs "Updated tasks":**
  - New tasks are those created in this meeting.
  - Updated tasks are tasks from earlier meetings that got an update in this one.
  - Absent people are stakeholders who weren't checked in.
- **Date and filename:** the meeting date and the file's date are when it *started* (falling back to scheduled). The filename's series part is reduced to letters, digits and hyphens, e.g. `ACME_Quarterly-Business-Review_2026-10-15_Minutes_v1.pdf`.
- **Summary:**
  - It's editable on the minutes page and stored in `meeting.ai_summary`.
  - It's labelled "AI-generated" only when a provider wrote it (Phase 5). Editing an AI summary keeps that label, since it's still AI-drafted, now reviewed.
  - Without AI, you can write one yourself, or leave it empty and the section is omitted.
- **Versions:** generating always adds a new version. Older ones stay listed, can be opened or shown in Finder, and can be sent again.

### Sending
- **Recipients:** the series' default distribution is pre-checked, and anyone in the customer's contacts can be added. Contacts without an email are shown but can't be ticked.
- **Methods:**
  - **Outlook draft**, recorded as *Drafted*.
  - **SMTP**, recorded as *Sent* or *Failed* with the error.
  - **"Already sent another way"**, recorded as *Sent* with method Manual.
- **History:** every attempt is kept per recipient, which is what makes "resend to people who say they never got it" work.
- **Settings:**
  - Stored in `settings.json` in the profile folder: sender, SMTP server/port/security/username, mail app, and subject/body templates with `{customer} {series} {title} {date}`.
  - It's a file, not a table, so it stays out of export bundles.
  - The SMTP password is only in the OS keychain (service "FortiMeeting").
  - Many Microsoft 365 tenants block SMTP sign-in, so the Outlook draft is the default whenever SMTP isn't set up.

### Dashboard
- **Status tiles:** a row of stat tiles with ring meters (each status's share of all tasks), counted by *effective* status, so overdue tasks count as Delayed.
- **Trend:** a two-series line (open vs closed) over the last 12 meetings that have happened, counted at the moment each ended. Points are labelled by the meeting's scheduled date. It has a legend, labels at the line ends, a crosshair and tooltip (mouse, or arrow keys when focused), and a table view.
- **Colors:** run through the dataviz palette validator on both surfaces (all checks pass). Delayed uses the reserved "serious" status color, always with its "!" icon and label.
- **Meeting list:**
  - Attendance is present / everyone on the roll call list (series stakeholders plus walk-ins).
  - Minutes status shows the latest version and how many people it reached.

### UI
- **Minutes** is a page per meeting: summary editor, live preview, and versions with their send history. It's reached from the meeting header (highlighted once the meeting is stopped), the dashboard, or the palette.
- **Settings** is a page reached from the sidebar footer or the palette. It's a normal form with a Save button; autosave applies to the meeting workspace.

### Change after review: sender asked for in the Send dialog
- Ticking yourself as a recipient doesn't tell the app who the sender is, and stopping to go to Settings mid-send was confusing. When no sender is saved, the Send dialog now shows a **From** section (name and email) with one-click "That's me" buttons for the customer's Fortinet contacts. It's saved to Settings on the first send and not asked again. Recording a manual send doesn't need it.

### Change after review: shared contacts (2026-10-29)
- **What you asked for:** "a global contact list for me and my account manager… available to all customers' contact pages." CLAUDE.md §3 is updated to match.
- **Model:** `contact.customer_id` is nullable, and NULL means shared. A `CHECK` keeps Customer-team contacts tied to a customer.
  - Migration 0004 rebuilds the table, since SQLite can't drop `NOT NULL` in place. It follows SQLite's documented procedure, which needs foreign keys off, so the migration is `-- no-transaction` with its own `BEGIN`/`COMMIT`.
  - A test upgrades a populated v3 database and checks that rows, links and foreign-key integrity survive and that enforcement is back on.
- **Where shared contacts appear:** everywhere a contact can be used, because every "contacts of this customer" query now also includes shared ones: pickers, stakeholders, roll call, assignees, decisions, distribution, recipients, and "That's me". Deleting a customer never touches them.
- **Emails stay unique** across a customer's own contacts plus the shared ones. Creating a shared contact whose email already exists under a customer is refused, with a pointer to "Share with all customers" on that contact instead.
- **"Share with all customers"** turns an existing Fortinet or Partner contact into a shared one.
  - Copies of the same person (same email) under other customers are merged into it. Their series links, distribution lists, roll call, task assignments, decision attributions and send history are re-pointed, then the copies are soft-deleted.
  - Where both the copy and the shared contact were linked to the same thing, the copy's link is dropped.
  - If a shared contact with that email already exists, the contact is merged into it.
- **Deleting a shared contact** asks first and warns that it affects every customer.

## Phase 4: Import, export, backup (2026-10-29)

### Your choices
- **New dependencies:** `zip` (v9; Deflate only via the pure-Rust `zlib-rs` backend, avoiding its heavy defaults) and `tauri-plugin-dialog` (official, v2.8) for native Open/Save/Choose Folder windows. Only the `dialog:allow-open` and `dialog:allow-save` permissions are granted.
- **Snapshots use `VACUUM INTO`**, not the C backup API. sqlx doesn't expose `sqlite3_backup_*`, and `VACUUM INTO` gives the same guarantee without unsafe code: a transactionally consistent copy, taken while the app runs, never a copy of the live file.
- **Schedule:** daily, keeping 14 per folder. Backups also run on meeting Stop, on app close, before every import and before every restore. All of it is configurable in Settings.
- **Other dependencies:** `csv` was already in the brief's stack. `tokio` (already in the tree via Tauri) is now a direct dependency for the backup timer.

### Backups (`src/backup.rs`)
- **Archive contents:** a zip of the snapshot, `media/` (PDFs, drafts) and `settings.json`, plus a manifest with the schema version and the reason.
- **Writing:** it's written once, then copied to each target folder under a `.partial` name and renamed, so a folder never holds half a backup.
- **Pruning:** each folder keeps its newest N. Only files named `FortiMeeting-backup-*.zip` are ever touched.
- **No folders configured:** backups go to `<profile>/backups`, so pre-import safety backups always happen.
- **Restore is staged.** The backup is unpacked to `<profile>/restore-pending/` and the app restarts. At the next start, before the database opens, the current database, WAL and media move to `replaced-<time>/` (kept, never deleted) and the backup takes their place.
  - Current settings are kept; the backup's settings are used only if there are none, e.g. on a new machine.
  - A backup from a newer schema is refused.
- **Scheduling:** a check runs every 10 minutes and fires if the newest backup across the folders is older than the interval.

### CSV import (`src/import/csv_import.rs`)
- **Templates** match the brief's columns, with one fictional example row. Headers are matched case-insensitively, unknown columns are ignored, blank lines are skipped, and a leading BOM is tolerated.
- **Lenient values:** `In progress`, `inprogress` and `done` → Closed; `M/D/YYYY` as well as `YYYY-MM-DD`; `40%`; secondary emails split on `;` or `,`.
- **Line numbers** match what a spreadsheet shows. The csv crate's own count skips blank lines, so it's computed from byte offsets.
- **Nothing is written while any row has a problem.** Every unknown assignee email needs a decision: an existing contact, or a new one (name guessed from the address, team chosen).
- **Commit:** a safety backup is taken first, then all rows are written in one transaction, sharing the task-key allocator with normal task creation.
- **Percent complete** from the CSV is set directly on the task, since there's no update to hang it on.
- **Tasks can be imported** into a meeting (they count as created there) or at series level. **Notes** need a meeting.

### `.fmeet` bundles (`src/bundle.rs`)
- **Contents:** `manifest.json`, `data/<table>.json` for every related row (soft-deleted ones included, so deletions propagate), and `files/<pdf_path>`.
- **What's included:**
  - **A series** brings its customer and all of that customer's contacts, plus any shared contacts it references.
  - **A whole customer** brings all its series.
  - Audio is optional in the brief and comes with Phase 5.
- **Import plans first, then applies the same plan.**
  - **By UUID:** a new row is inserted, an identical row is skipped, and a different row is a conflict, defaulting to the newer `updated_at`. "Keep mine", "Take theirs" and "Take theirs for all" are offered. Rows that differ only in `updated_at` aren't shown.
  - **Same customer created on both machines** (same short code, different UUID): the import is blocked until you choose "Merge into your …". This is the realistic colleague-handoff case.
  - **Same person on both machines:** an incoming contact with a new UUID but an email you already have (same customer, or shared) is matched to your contact, and incoming links are re-pointed.
  - **Task key collisions:** a task whose key or sequence is taken by a different task gets the next free key above both sides' maximum, and is listed as `ACME-0001 → ACME-0002`.
  - **Minutes version collisions** are re-numbered. A PDF whose path already holds different content is written under a new name.
  - **Duplicate links:** link rows that already exist live (same pair) are skipped. A second primary owner for a task is added as a secondary, with a warning.
- **Apply:** a backup is taken first, then everything goes in one transaction. If any row fails, nothing is imported and the message names the row.
- **Version checks:** a bundle from a newer schema or format version is refused.

### UI
- **Export:** "Export…" on the customer and series pages, and in the meeting palette.
- **Bundle import:** from Home, Settings → Handoff, and the palette. It shows what the bundle is, the counts, a merge checkbox when customers clash, contacts matched by email, re-keyed tasks, and each conflict with a field-by-field mine/theirs table.
- **CSV import:** on the series page (tasks) and in the meeting palette (tasks or notes).
- **Settings → Backups:** folders (via a folder picker), schedule, how many to keep, the Stop and close toggles, Back up now, and the backup list with Restore.

### Tests
- **E2E:** native dialogs can't run in a browser, so in E2E mode the frontend answers `plugin:dialog|open/save` with a path the test sets. The bridge stages restores but can't restart.
- **File databases in tests:** `VACUUM INTO` on sqlx's in-memory test database writes into SQLite's in-memory file system, not to disk, so tests that back up use file databases.

## Phase 5: Audio and AI (2026-10-29)

### Your choices
- **New dependencies:** `reqwest` (rustls with the OS trust store) for the AI provider APIs and the one-time Whisper model download; `audiopus` (bundled libopus) plus `ogg` to store recordings as Ogg Opus, as the brief asks. `cpal` and `whisper-rs` were already in the brief's stack.
- **CMake is required to build** (whisper.cpp and libopus compile from source). It was installed with Homebrew. libopus's old `cmake_minimum_required` is rejected by CMake 4, so `src-tauri/.cargo/config.toml` sets `CMAKE_POLICY_VERSION_MINIMUM=3.5` for everyone.
- **Default Whisper model:** `small.en`, downloaded once on first use into `<profile>/models/` (outside `media/`, so backups don't include 466 MB). `base.en`, `small.en-tdrz` and `large-v3-turbo` are also available.
- **System audio** (Teams and Zoom remote voices via ScreenCaptureKit) is deferred to a follow-up, as you chose.

### Recording
- **Capture:**
  - The default microphone is captured on its own thread, because CoreAudio streams can't move between threads.
  - Audio is mixed to mono and linearly resampled to 16 kHz in a streaming `Downmixer`, then appended to `media/audio/<meeting>.pcm` (16-bit).
  - The UI polls the level and elapsed time every 300 ms.
- **Encoding:** on meeting Stop, on app close, or at the next launch after a crash, the PCM is encoded to `media/audio/<meeting>.opus`. That's 16 kHz mono, 24 kbit/s, VoIP mode, about 11 MB per hour of speech. The meeting's `audio_path` is then set and the PCM is removed. Recording again in a resumed meeting appends to the same file.
- **Rules:**
  - You can only record a running meeting, and only one meeting records at a time.
  - Stopping the meeting stops the recording.
  - The red REC button with elapsed time and a level meter is the visible indicator.
- **Consent:** the first recording in each series shows the all-party-consent reminder. Acknowledging it is stored on `meeting_series.recording_notice_at` (migration 0005), so it travels with a handed-off series.
- **macOS permission:** `src-tauri/Info.plist` provides `NSMicrophoneUsageDescription`, which macOS requires before it allows microphone access.

### Transcription
- **Runs locally:** whisper.cpp through `whisper-rs`, on the GPU via Metal on Apple Silicon. On this M4 Max, `base.en` did 9 s of speech in about 0.3 s.
- **When:** in the background after Stop when "transcribe automatically" is on and the model is present. It can also be started from the Minutes page, which polls progress and offers Cancel.
- **Output:** `[mm:ss] text` lines. The transcript is editable, and you can paste one in for a meeting that wasn't recorded.
- **whisper-rs bug worked around:** 0.16's `set_abort_callback_safe` boxes the closure twice but casts the pointer back as the concrete closure, so whisper.cpp aborted at random with error -6. The raw `set_abort_callback` with a trampoline that reads our `AtomicBool` is used instead.
- **Diarization:**
  - Whisper doesn't label speakers.
  - `small.en-tdrz` (tinydiarize) marks speaker *changes* ("— speaker change —"), not identities. It's experimental and opt-in.
  - Reliable "me vs them" labels will come with system-audio capture, from separate streams.
  - True speaker identification would need a separate embedding model, which isn't planned.

### AI summaries
- **Providers:**
  - **Claude:** `claude-opus-5-5` by default. Raw HTTPS, because there's no official Rust SDK. API version `2026-10-21`, `output_config.effort: "medium"` set explicitly (the model's default), `max_tokens` 16000, non-streaming with a 10-minute timeout. The server-side refusal fallback (`fallbacks: "default"`, beta `server-side-fallback-2026-07-01`) is on, so a safety decline is re-run on another model rather than failing. A `refusal` or `max_tokens` stop is reported, never shown as a summary.
  - **OpenAI** (Chat Completions), **Gemini** (`generateContent`) and **Ollama** (`/api/chat`, local).
  - **Model names** for OpenAI, Gemini and Ollama are yours to set in Settings. I didn't hard-code names I can't verify are current.
- **Privacy:**
  - Every run names its provider, and nothing is sent before you press Summarize.
  - "See what will be sent" shows the exact prompt.
  - Cloud runs say which company receives the data.
  - Keys live only in the Keychain (service "FortiMeeting", accounts `ai:<provider>`).
- **Prompt:** the template (editable in Settings) gets the meeting header, attendees, decisions, new and updated tasks with their updates, notes and the transcript, so the summary matches what was captured by hand. Without a transcript, it summarizes the items.
- **Storage:** the result goes to `meeting.ai_summary` with `summary_provider` set to "Provider (model)", which marks it AI-generated in the minutes. It stays editable, and running again replaces it.
- **Errors** are translated: rejected key, unknown model (with `ollama pull` advice for Ollama), rate limits and overload. Overload and rate limits get one retry.

### Tests
- **Unit tests:** the downmixer, the Opus round trip and append, transcript formatting, the job registry, prompt building, each provider's request and response shapes, and a real HTTP exchange with a local fake server for Claude.
- **Opt-in hardware tests** (`#[ignore]`): live microphone capture, and Whisper on a real model with real speech (run with `say` + `afconvert`; it passes).
- **E2E:** the bridge runs the real consent and running-meeting checks with a simulated recorder (no microphone in tests), and summaries go through the real Rust provider code to a fake Ollama server in the Playwright test.

## System audio: "you" vs. "the call" (2026-10-29)

- **Capture:** ScreenCaptureKit through the `screencapturekit` crate (macOS 13+, the stretch dependency the brief names). It records what the Mac plays, i.e. the remote side of Teams/Zoom/Webex, without a loopback driver. FortiMeeting's own sounds are excluded. ScreenCaptureKit requires a display filter, so it also delivers video, at a token 2×2 pixels and 1 fps, which is discarded. Only sound is kept.
- **Two tracks:** the mic goes to `<meeting>.opus`, the call to `<meeting>.system.opus` beside it, by naming convention, so no migration is needed. `meeting.audio_path` stays the mic track, or the system track if only that exists. Both are written through `AlignedWriter`, which pads silence when a stream falls behind the wall clock (system audio only arrives while something plays), so timestamps line up across tracks.
- **Transcript:** each track is transcribed separately and merged by time as "<your first name>: …" and "Remote: …" ("Me" if no sender name is set in Settings). On speakers rather than headphones the mic also hears the call. A mic segment whose words mostly (≥60%, at least 3 words) match a remote segment within 4 seconds is treated as that echo and dropped. Headphones give the cleanest result.
- **Permission:** macOS asks once for Screen & System Audio Recording. If it's denied or unavailable, recording continues with the mic only, and the reason is shown. In `pnpm tauri dev` the permission is attributed to the terminal app that launched it.
- **Setting:** "Also record the call" is on by default, and can be turned off in Settings → Transcription.
- **Build:** the crate is a Swift bridge. Its build script's rpath doesn't apply to our binaries, so `build.rs` adds `-rpath /usr/lib/swift` on macOS (the runtime is in the dyld cache); without it the test binary aborts at load.
- **Limits:** everyone on the far side is one "Remote" speaker. Per-person labels would need a speaker-embedding model, which isn't planned (see Phase 5). `.fmeet` bundles still don't carry audio (unchanged from Phase 4).
- **Tests:** unit tests cover the aligned writer (pads gaps, not jitter), two-track finalize and crash recovery, and the merge with echo removal. An opt-in hardware test (`cargo test -- --ignored captures_system_audio`) plays a phrase with `say` and checks it was captured; it needs the permission. E2E covers the two-meter indicator and the setting.

## Ollama setup help (2026-10-29)

- Settings → AI lists the models the local Ollama has (`GET /api/tags`, read-only, local) in a dropdown instead of a free-text name. If none is chosen, the first one is picked. A saved name Ollama no longer has stays visible as "(not found)". Changing the address or pressing Refresh asks again.
- If Ollama can't be reached, Settings and Summarize both say "Ollama isn't installed or isn't running" with the install route. If it's running with no models, Settings explains `ollama pull`.
- With no Ollama model saved, Summarize uses the first model Ollama has installed (backend `media::resolve_model`, mirrored on the Minutes page, which names the model it will use). Before this, a dropdown auto-filled in Settings but never saved left Summarize greyed out.
- The Minutes page disables Summarize, with a reason, until the chosen provider has a key (cloud) and a model (or, for Ollama, an installed one).
- `formatBytes` gained a GB step (model sizes, large backups).

## Series colors and a calmer sidebar (2026-10-29)

- **Your choices:** every series starts red; you can pick another color per series. Older meetings fold into collapsed groups.
- **Storage:** `meeting_series.color` (migration 0006) holds a color name, or NULL for the default red. The backend accepts only the eight names, and saving "red" stores NULL. Bundles copy columns generically, so a series' color travels with a handoff.
- **Palette:** the eight-hue categorical palette from the data-visualization guide, light and dark steps (`--sc-*` in `app.css`). Checked against our sidebar surfaces with its validator: all checks pass in both themes. Four light shades are under 3:1 contrast against the sidebar, which is allowed because the series name always sits next to the color. The picker shows swatches in the validated order, so neighbours stay distinct, with red last but preselected. Each swatch is a labelled radio (keyboard and screen reader).
- **Where it shows:** the series and Meetings icons use the series color; each meeting's icon uses a softer mix of it (`color-mix` toward the muted text color). Text stays in the normal ink colors.
- **Folding:** a series shows all upcoming meetings plus the last 3, then "Earlier in <this year>" and one group per earlier year, collapsed by default. It doesn't fold when that would hide fewer than 3 meetings. Enter or click on a group opens or closes it without navigating. Opening a meeting from anywhere (palette, links) expands its group. The open/closed state is remembered like other sidebar rows.

## Phase 6: Packaging (2026-10-29)

### Your choices
- **Notarization:** you store Apple credentials once with `xcrun notarytool store-credentials fortimeeting`. `scripts/release-macos.sh` uses that Keychain profile, so no secret is in the repo or visible to me.
- **Windows/Linux:** a GitHub Actions workflow, since they can't be built on a Mac. Nothing is pushed for you.

### macOS
- **Signing:** with the Developer ID certificate from your Keychain; the identity is looked up at build time, not hard-coded (`signingIdentity: null` in `tauri.conf.json`).
- **Hardened runtime** (required for notarization), with `Entitlements.plist` granting `com.apple.security.device.audio-input`. Without it the signed app couldn't use the microphone. The script verifies the entitlement in the signed app. System audio needs no entitlement (TCC permission only).
- **Notarizing:** the DMG is notarized and stapled, which covers the app inside. Tauri's built-in notarization only supports Apple ID/password or API-key environment variables, so the script calls `notarytool` with the Keychain profile instead.
- **Minimum macOS 13** (ScreenCaptureKit audio).

### CI and release workflows
- **`ci.yml`:** lint, Vitest, build, clippy and `cargo test` on macOS 14, Ubuntu 24.04 and Windows 2022. This is the first time the code is compiled for Windows and Linux; platform-specific code (system audio, Metal) is behind `cfg(target_os = "macos")`, and the keyring crate's defaults cover the Windows Credential Manager and the Linux Secret Service.
- **`release.yml`:** on a `v*` tag, builds with `tauri-action` into a draft release. macOS in CI is unsigned unless Apple secrets are added to the repo; the local script is the main macOS route.
- **Linux dependencies:** WebKitGTK 4.1, ALSA (`libasound2-dev` for the mic), CMake and clang (whisper.cpp, libopus). The `.deb` depends on `libasound2`.
- **Not verified here:** I can't run GitHub Actions or a Windows/Linux machine from this Mac, so the first CI run is the real test of those builds.

### First run and sample data
- **Welcome screen:** when there are no customers, the home page asks for your name and email (sender of minutes, your transcript label), then offers: explore with sample data, add a customer, or import a `.fmeet` bundle.
- **Sample data** (`src-tauri/src/sample.rs`, also in Settings → Sample data):
  - Two fictional customers. Northwind Logistics has a bi-weekly SD-WAN rollout (5 held meetings, 1 upcoming) and a quarterly review. Contoso Health has a monthly security review. Its account manager is a per-customer contact, never a shared one, so nothing from the samples appears under your own customers.
  - The held meetings are backdated: start and end times, check-ins, updates, notes and decisions. Tasks move through every status, including one overdue (shown as Delayed).
  - Everything is fictional (`.example` email domains); customer notes say "Sample data … Safe to delete".
  - It refuses to run twice, or while a meeting is running.
- **Tests:** a unit test checks the generated workspace and re-running after deletion. E2E covers the Settings button and the refusal. The welcome screen was checked by screenshot, because the E2E database always has customers.

## Brand graphics (2026-10-29)

- **Source:** your FortiMeeting graphics package. It contains raster assets only; its README notes the colors are design values, not an official Fortinet specification.
- **App icon:** the package's 1024 px icon is a full-bleed white square, which looks oversized in the macOS Dock. `src-tauri/app-icon.png` is a macOS-shaped version made from it: an 824 px rounded tile (radius 185) centred on a transparent 1024 canvas, with a soft shadow. Every platform size (`icns`, `ico`, PNGs, Windows tiles) is generated from it with `npx tauri icon src-tauri/app-icon.png`. Android and iOS outputs are deleted (desktop only). It replaces the old placeholder `app-icon.svg`.
- **In the app:** the sidebar shows the wordmark (`src/assets/brand/logo-light.png`, reversed `logo-dark.png` in the dark theme, 22 px tall). The welcome screen shows the mark alone (`mark.png`, cropped from the primary master; its bubble interior is opaque white, so it works on both themes).
- **Minutes PDF:** the 640 px light wordmark (`src-tauri/assets/logo.png`, ~50 KB, ~340 dpi at the 0.26 in height it prints) is embedded with `include_bytes!` and served to Typst as `/logo.png`, top-right of the header.
- **Accent color unchanged:** the UI accent stays `#c8202c` rather than the logo red `#EE3124`. White text on `#EE3124` is about 3.9:1, below the 4.5:1 needed for button and label text; the darker red keeps text legible, and the logo keeps its own red.
- **Letterhead and logo sheet** (Print/) aren't used: the minutes layout already plays that role.

## MacWhisper and Azure OpenAI (2026-10-30)

### MacWhisper for transcripts
- **What it can do:** checked against MacWhisper 15.9. `mw` has only `version`, `models` and `transcribe`, and its Shortcuts actions also stop at transcribing, so it can't record or summarize. You chose transcribe-only: FortiMeeting records, MacWhisper makes the transcript, and summaries stay with the AI providers.
- **Setting:** Settings → Transcription → Engine (`Built in` by default, or `MacWhisper`). `mw` is expected at `/Applications/MacWhisper.app/Contents/MacOS/mw` (`transcription.macwhisper_path`).
- **How it runs:** each Opus track is decoded to a temporary 16 kHz WAV and sent to `mw transcribe --format json -o …`. The temp files are removed however the run ends. `--persist` isn't used, so nothing lands in MacWhisper's history. Cancel kills the `mw` process.
- **Labels:** with mic and call recorded separately, the mic runs with `--no-speakers` and is labelled with your first name; the call runs with `--speakers` and keeps "Speaker 1, 2…". With a single track, everyone is separated by voice. If several people share your microphone while a call is recorded, they all get your name; turn off "Also record the call" for in-room meetings to have them told apart.
- **Silent call track:** treated as no call track at all, with either engine, so a voice heard by the mic isn't labelled as you. With MacWhisper, everyone on the mic is then separated by voice; lines it can't place are labelled `Unknown` so Who's who can name them (short clips can come back with no speakers).
- **Details:** silent tracks are skipped rather than sent. Same-speaker segments that end mid-sentence are rejoined. `mw` reports no percentage, so progress only moves between tracks.
- **Privacy:** MacWhisper uses whichever model is selected in its app. If that's a cloud model, audio goes to that service; Settings shows the selected model and says so. Asking `mw` for its status can open MacWhisper, so it's only asked when that engine is chosen.
- **Tested:** unit tests use a fake `mw` script (arguments, cleanup, failure, cancel, two-track labels). An opt-in test ran the real `mw` on a two-voice clip and labelled both voices.

### Azure OpenAI for summaries
- **Why:** Microsoft 365 Copilot has no API keys (delegated sign-in only, beta, needs IT consent to broad read permissions), so it can't work like the other providers. Azure OpenAI can, and suits a company already on Microsoft.
- **Request:** the v1 API, `POST {endpoint}/openai/v1/chat/completions`, with an `api-key` header and the deployment name as `model`. No `api-version`. `max_tokens` isn't sent, because its name differs between model families.
- **Settings:** endpoint and deployment name in Settings → AI; the key in the Keychain (`ai:azure-openai`). A pasted `/openai/v1/` suffix is tolerated. The endpoint must be HTTPS so the key can't travel in the clear (`http://127.0.0.1` is allowed for tests).
- **Errors:** missing deployment, rejected key and content-filter blocks each get a clear message.
- **Not verified:** tested against a local stand-in, not a real Azure deployment. Key-based access may be disabled by a company's policy, in which case this needs Entra sign-in instead.

## Who's who: names for transcript voices (2026-10-30)

- **Why:** diarization tells voices apart but not who they are, and minutes need to say who said and owns what.
- **How:** the Transcript card lists each voice with its longest lines, and you type or pick a name (attendees first, then absent stakeholders, then other contacts; anything can be typed for a guest). "Apply names" swaps the labels in the saved transcript. Giving two voices one name, or one voice another's label, merges them. It folds away when everyone is matched and reopens to correct a name.
- **Logic:** `src-tauri/src/speakers.rs`. Labels are only read at the start of a stamped line, so a sentence mentioning "Speaker 2" is untouched, and renames happen all at once so voices can be swapped. A transcript counts as labelled only when most lines are, so a colon in an unlabelled Whisper transcript doesn't invent a speaker. `Remote` counts as a placeholder too, so a built-in two-track transcript with one person on the call can be named.
- **Stored as text:** names go into the transcript, not linked to contact records. That keeps it editable by hand and exported as-is; it also means nothing updates if a contact is renamed later.
- **Summary rule:** added to the fixed system instructions, not the editable template, so it also applies to templates already saved in settings: state who said or owns something only when the transcript or items show it, and never guess a placeholder's identity or print it. These instructions aren't shown by "See what will be sent", which shows the prompt.
- **Hearing a voice:** each sample has a ▶ button that plays that moment. Opus playback in the web view can't be relied on, so the backend cuts a clip (`recording_clip`): it decodes only that stretch, starting just before it so an hour-long file costs no more than a short one, mixes the mic and call tracks, and returns a WAV as raw bytes, played from a `blob:` URL. The app's CSP gained `media-src 'self' blob:` for this. Playback starts 0.3 s early and runs to the next line, 3 to 12 seconds, because transcript times are whole seconds.
- **Limits:** no voice memory between meetings (`mw` offers no voice profiles, and stored voiceprints raise consent questions). An existing summary isn't rewritten; the app says to summarize again.

## Recording more on a meeting (2026-10-30)

- **Your choice:** new recording is added to the end of the transcript, so names and edits are never lost.
- **How:** the audio has always been appended. On Stop, if the meeting already has a transcript and there's new audio, only the new audio is transcribed, with either engine. Its lines go after the existing ones with times counted from the start of the whole recording.
- **Numbering:** speaker detection starts from 1 on each run and a new "Speaker 1" needn't be the earlier one, so new numbers continue from the highest in the transcript. You match them in Who's who; two that turn out to be the same person can be merged.
- **Unchanged:** a first recording transcribes as before. Stopping a resumed meeting without recording more leaves the transcript alone. **Transcribe again** on the Minutes page is still a deliberate full re-run that replaces the text, names included.
- The transcript is read again when the run ends, so edits made while it ran are kept.

## Summaries in sections (2026-10-30)

- **Why:** the first real summary came back as one paragraph, which reads badly in minutes.
- **Prompt:** the default now asks for plain-text sections (Overview, Key discussion points, Next steps) with `- ` bullets. A saved prompt still identical to the old default moves to the new one on load; a customized prompt is never touched. With a fictional transcript, `qwen3:4b` followed the layout in 3 of 3 runs.
- **Layout:** the summary stays editable plain text. `minutes::summary_blocks` turns it into headings, bullets and paragraphs for the PDF and preview, so a hand-written summary gets the same treatment. Short name-like lines followed by more text count as headings. Stray Markdown (`##`, `**`, `* `) is tidied, because models add it even when told not to.

## Action-item emails (2026-11-02)

- **What:** on the Minutes page, **Send action items** emails each task owner their own list: only their tasks, one email per person. Your choices: primary and secondary owners both get a list (secondary items are marked "(supporting)"); the list is in the email body, with no PDF; everyone with tasks is included (customer, partner, Fortinet), and anyone can be unticked.
- **Scope:** "From this meeting" covers tasks created or updated in this meeting. "All open" covers every task in the series that isn't closed. Closed tasks are left out of both, since there's nothing left to do. Overdue items come first, then by due date.
- **Each item:** key, title, due date (or OVERDUE, was due…), status, % complete, and the latest update (shortened to 200 characters).
- **Sending:** an optional note goes under the greeting in every email. Methods are the same as the minutes: SMTP, an Outlook draft per person, or "already sent another way". With SMTP, one person's failure is recorded and reported and the others still go out.
- **History:** stored in `action_item_send` (migration 0007): who, address, scope, item count, method, status. It's shown in the dialog with each person's last send, and travels in `.fmeet` bundles. The mail builder's attachment became optional so these emails have no attachment.
- **Fixed in testing:** the dialog's setup on opening tracked the scope, so choosing "All open" snapped back to "From this meeting". It now runs untracked.

## Owners, and shared contacts in pickers (2026-11-02)

- **Why:** you and your account manager are shared contacts used across every customer. You own tasks, and either of you may run a meeting.
- **Task owner picker:** shared contacts were always included, but the list stopped at the first 8 names, so you two often weren't visible without typing. Shared contacts now come first, marked "Shared · Fortinet", and the list shows up to 50 names, scrolling. The decisions "decided by" picker works the same way.
- **Owners:** migration 0008 adds `owner_contact_id` to `meeting_series` (who runs the series) and to `meeting` (who ran this one, when someone else covered it). A meeting with no owner of its own has the series owner. Either must be one of the customer's contacts or a shared one. The pickers list shared contacts first, then the customer's people by team.
- **Where it shows:** series page ("Owner: …"), the Meetings list (Owner column), and the minutes header in the PDF and preview.
- **Feed filter:** the meeting's "Owner" filter looked like the place to assign owners, so it's now labelled "Show tasks for". It always lists shared contacts, so "my tasks" is one pick away even before you own any there, then others who own tasks in the feed.
- **Bundles:** a shared contact referenced only as an owner is exported with the series, so a handoff imports cleanly (tested).

## New tasks open their details; ⌘K stays with the customer (2026-11-02)

- **New tasks:** a new task usually needs a description, owners and a due date, so Enter in the task entry now adds it and opens its editor under it. A **Multi-task entry** switch (next to Task/Note/Decision, or ⌘K) makes Enter add and stay for the next one, for jotting down a list. Shift+Enter always does the other. The choice is remembered on this computer. Notes, decisions and updates are unchanged.
- **⌘K inside a customer:** on any page within a customer (series, meetings, minutes, contacts), Go to lists only that customer's places; actions like Settings and Home stay. A chip in the palette ("HIG only" ⇄ "All customers", Option+A) widens it. If nothing in the customer matches what's typed, matches from other customers are listed under "Elsewhere" rather than showing nothing. On the home page nothing is narrowed.

## Correcting an update (2026-11-02)

- An update given in this meeting can now be edited, not just removed. Fix the text or fill in a % complete that was missed. **Edit** sits next to **Remove** in the task's update timeline. Enter in the % box (or ⌘Enter) saves; Esc cancels the correction without closing the task.
- As with removal, only updates from the current meeting can be changed, so earlier meetings' records stay as they were given. Afterwards the task's % complete follows its latest update that has one (`task::edit_update`, same validation as adding).

## Roll call: pick from a list (2026-11-02)

- **Add attendee** opens a list of everyone not yet on the roll call as soon as it's clicked or focused (shared contacts first, marked "Shared"), so people can be picked without typing; typing narrows it. The last line is always "+ Add as new contact" (it asks for a name first, then creates a contact of the team chosen beside the field).
- **Fixed:** suggestions couldn't be clicked before; only Enter worked. Clicking now adds the person; hovering highlights. Esc closes the list first, without leaving roll call.

## 0.1.4: editing flow and meetings left running (2026-11-04)

- **Single card / Multi card:** a switch in the filter bar (and ⌘K), remembered. Single (the default, for laptop screens): opening a card or its editor folds every other card. Multi keeps them open. **Expand all** still opens everything when asked.
- **Leaving a card saves it, with Undo:** however an editor closes (Done, Esc, ⌘Enter, opening another card), it saves. If anything changed since it opened, a toast "Saved HIG-0010 · Undo" stays 8 seconds. Undo restores the card as it was when opened: title, description, levels, status, due date, owners and decision links (for notes the text; for decisions all fields). Updates added meanwhile stay; each has its own Remove.
- **Esc / ⌘Enter:** both save and close, back to the list with that item selected and the keyboard in the feed. In the list, Esc collapses the selected card if it's open, else folds all open cards (Multi card). An editor, the entry bar and pickers still take Esc first.
- **Delete moved** to the bottom-left of the editor, with Done at the bottom-right and still at the top, so a long card needn't be scrolled up and Done and Delete aren't side by side. It still asks to confirm.
- **Task key links:** any key like `HIG-0010` in a note, task description, update or decision is a link. In the same meeting it selects and opens that task; otherwise it opens the series' running meeting, else its most recent past one, else its next one (`task::find_by_key`), with the task shown. Unknown or closed tasks say so.
- **Meetings left running (a lid closed mid-meeting gave a 21-hour meeting):** an app-wide guard watches the running meeting. Activity is typing, clicks or recorded sound (sampled while recording); a sleeping Mac is not activity. After 60 idle minutes it asks "Still in the meeting?"; with no answer in 5 minutes it stops the meeting with `ended_at` set to when activity stopped (`meeting::stop_at`, which only accepts a time between start and now). Both times are in Settings → Meetings left running (0 = off; the countdown is at least 1 minute). A wrongly stopped meeting resumes with Resume. Tested with a simulated 21-hour sleep.

## How attendees joined (2026-11-04)

- **Your choice:** a per-series default. Each series has "How people usually join" (Web meeting, In person, Phone; Web until set) in its Edit form. Checking someone in starts them with it; a small picker beside each checked-in person changes it for that person, that meeting.
- **Storage:** migration 0009 adds `roll_call.join_mode` and `meeting_series.default_join_mode`. Unchecking and checking again keeps the chosen mode. A mode can only be set for someone checked in.
- **Minutes:** attendees show it, e.g. "Dana Whitfield, IT Director (in person)", in the PDF and the preview.

## Two Ollama options: this Mac and remote (2026-11-04)

- **Your choice:** this Mac plus one remote. "Ollama (remote)" is its own provider with a name (default "Home server"), address and model, for Ollama on another machine reached over Tailscale or a private network (that machine needs `OLLAMA_HOST=0.0.0.0`). Settings → AI shows both rows, each listing its machine's models; the remote row starts empty and is optional.
- **Honest wording:** the remote shows as "Ollama on Home server" in Summarize with, and its runs are marked "AI-generated · Ollama on Home server (model)". The Minutes page says it runs on that host over your private network, not "on this Mac"; the prompt preview names the host. If it can't be reached, the message names the host and suggests checking Tailscale or the network. With no model chosen, the first one the remote has is used, as for the local one.

## Teams (2026-11-04, scoped to a series the same day)

- **Your choice:** teams are working groups inside one series (Server Team, Security Team), not tied to Customer / Fortinet / Partner, and not shared across series: another series has its own, unrelated teams. They're managed on the series page (Teams card: New team, Edit, Delete; ⌘K in a meeting → "Teams for this series"). Members can be anyone the series' customer has, plus shared contacts, from any side, and a person can be in several teams. The contact's Customer / Fortinet / Partner field is labelled **Side** so it isn't confused with teams.
- **A team owns a task:** the Assignees picker lists the series' teams after people. A task can have people, teams, or both. A team is never the primary (the first person is). The feed shows the team on the task, and "Show tasks for" can pick a team; picking a person includes tasks their teams own. The minutes say "Team: Server Team". Action items go to every member, marked "(via Server Team)", and someone also named on the task gets it once.
- **Membership follows the team:** ownership is stored as task → team, so whoever is in the team gets its tasks. Deleting a team leaves its tasks with their other owners. Deleting a contact takes them out of their teams. Deleting a series or customer deletes its teams.
- **Storage:** migration 0010 adds `team`, `team_member` and `task_team`; 0012 adds `team.series_id` (an existing team moved to the series whose tasks it owned). Teams travel in `.fmeet` bundles with their series.

## Merging tasks and notes (2026-11-04)

- **Your choice:** merge into one existing task, which keeps its key. Open a task → "Merge others into this…", or a note → "Merge into a task…", or ⌘K "Merge tasks or notes into one task". The dialog picks the task to keep and what goes into it (tasks and this meeting's notes, by keyboard type-ahead).
- **What happens:** merged tasks are closed with an update "Merged into HIG-0010" and their card links to it; merged notes leave the feed and the minutes. The kept task gets an update "Merged in HIG-0007 and a note (see History)". Decisions tagged to a merged task now tag the kept one. Merging into a task that was itself merged is refused; things merged into a task you then merge follow it to the new one.
- **History tab:** on the kept task (Details | History (n); ←/→ switch tabs). Each merged task shows its description and updates; each note its text. "Send to main card" copies an entry into the kept task's updates as "From HIG-0007: …", dated when it was first written and filed under the meeting it came from. It doesn't change % complete, and each entry can be sent once ("✓ On the main card").
- **Same series only**, since task keys and feeds are per series. **No unmerge:** nothing is deleted, and the merged items stay readable in History and on their own closed cards.
- **Storage:** migration 0011 adds `task.merged_into_id`, `note.merged_into_task_id` and `task_update.copied_from`. They travel in `.fmeet` bundles; the import now checks foreign keys at commit, since a merged task can point at one later in the file.

## FluidVoice transcripts (2026-12-16)

- **Why:** speaker labels needed MacWhisper Pro. FluidVoice (free) has a meeting recorder, FluidMeet, that records the call, tells speakers apart and lets you name them, and a Local API on this Mac.
- **What the API offers:** checked against FluidVoice 1.6.15. `POST /v1/transcribe` returns text only (no times, no speakers), so it isn't used. `GET /v1/meetings` lists FluidMeet recordings, and `GET /v1/meetings/transcript?id=…&format=json` gives segments with `startSeconds`, `speakerID` and `isLikelyEcho`, plus a speaker list with `displayName` and `isLocalUser`. You chose import from FluidMeet; FluidVoice does the recording and FortiMeeting's own recording and engines stay as they were (MacWhisper kept).
- **Matching:** the recordings are listed with the one that overlaps the meeting's start and end first (an open end counts as now). One that overlaps is preselected; otherwise you pick. Recordings still transcribing can't be picked, and are refused if sent anyway.
- **Transcript:** written in the usual `[mm:ss] Name: text` form, so Who's who, renaming and summaries work unchanged. Times count from the meeting's Start when it has one, otherwise from the recording's start. You (`isLocalUser`) get your first name, as with two-track recordings. FluidVoice names are cleaned into labels Who's who can read (`speakers::label_from`: no punctuation, capital first letter, at most 5 words and 50 characters); a missing speaker becomes `Unknown`. Likely echoes are dropped. Importing replaces the current transcript; the button says so.
- **Connection:** always `http://127.0.0.1:{port}`, port in Settings → Transcription (`transcription.fluidvoice_port`, default 47733). No proxy, no redirects, no `Origin` header (FluidVoice refuses browser-style requests), so the request comes from Rust, not the webview. The API has no key. Nothing leaves the Mac.
- **Tested:** unit tests against a fake server (ranking, names, echoes, offsets, errors, a refused unfinished recording); an e2e test imports through the UI; an opt-in test (`cargo test real_fluidvoice -- --ignored`) imported a real 57-line, 5-voice FluidMeet recording, printing counts only.
- **Not done:** no automatic import after Stop, since FluidVoice may still be finishing the transcript then. FluidVoice audio isn't copied, so Who's who has no ▶ samples unless the app also recorded.


## Renamed to Cadenze (2026-12-17)

- **Why:** the app is going public and to other people in the company, so it no longer carries Fortinet's name or assumes everyone works there. Your choice of name: **Cadenze** (a play on cadence), tagline "Meet. Capture. Assign. Follow Up." This supersedes the FortiMeeting names in the entries above.
- **Your side of the meeting:** the `Fortinet` team is now `Internal` (migration 0013 rebuilds `contact`, as 0004 did, because a CHECK constraint can't change in place; `updated_at` is kept so a later bundle merge doesn't see every contact as edited). Settings → You → **Your company** (`company_name`) names it wherever it shows: badges, roll call, pickers, the minutes' attendee headings and the AI prompt. Empty shows "Internal". A new Internal contact with no organization gets your company's name. Your choice: "Internal" plus a company setting, over "Our team" or "Host".
- **Moving from FortiMeeting** (`src/legacy.rs`): the identifier is now `app.cadenze.desktop`, which moves the app data folder. On first launch, if Cadenze has no `profiles/`, the one in `app.fortimeeting.desktop` is moved (renamed, not copied) and a `MOVED-TO-CADENZE.txt` is left behind. `fortimeeting.db` (with its `-wal`/`-shm`) becomes `cadenze.db`, the database last so a stop halfway finishes next launch. After a move, **Your company** is filled from the organization most of your Internal contacts share. `FORTIMEETING_DATA_DIR` still works next to `CADENZE_DATA_DIR`.
- **Keychain:** the service is now "Cadenze". A missing secret is looked for under "FortiMeeting", copied across and the old item deleted; macOS may ask once whether Cadenze can read it. Clearing a secret clears both.
- **Old files still open:** backups named `FortiMeeting-backup-*.zip` (kind `fortimeeting-backup`, database `fortimeeting.db` inside) are listed, restored and pruned with Cadenze's own; folders are sorted by time, since the old prefix sorts after the new one by name. Bundles are now `.cadenze` (format `cadenze`); `.fmeet` files import, with team `Fortinet` read as `Internal`. The `Team` enum also accepts "Fortinet" through a serde alias.
- **Test data:** fixtures and sample data use `yourco.example` and generic product names ("Upgrade firewall firmware") instead of Fortinet's.
- **Branding:** from your Cadenze brand kit. App icons come from the kit's macOS icon (rounded tile with a transparent margin), copied to `src-tauri/app-icon.png` and run through `npx tauri icon`, then the kit's own `icon.icns` and Windows `icon.ico` replace the generated ones. The sidebar shows the no-tagline lockup (SVG, light and dark versions, 44 px tall since the symbol is part of it), the welcome screen the symbol, and the minutes PDF the 1200 px light lockup at 0.4 in. The accent moves from red to the brand's indigo `#3155F2` (5.7:1 with white text; `#4A68F7` in the dark theme); red stays for danger.
- **Not changed:** existing contacts keep their organization (e.g. "Fortinet"); webview preferences (sidebar folds, feed filters) start fresh, because the webview's storage also follows the identifier.

## Published as open source (2026-12-17)

- **Where:** a new public repository, `infosecmonkey/Cadenze`, starting from the renamed code as a single commit. The FortiMeeting repository stays private as the archive of the earlier history and the FortiMeeting 0.1.2–0.1.5 releases. Your choice: a fresh repository over renaming the old one, so the Fortinet branding in the old history and releases isn't published.
- **License:** MIT (your choice), in `LICENSE`, with `license` set in `Cargo.toml` and `package.json`.
- **Checked before publishing:** no secrets, real customer or colleague names, signing details or private addresses in the code or history. The public commit uses your GitHub no-reply address.

## Updates and the 0.2.0 release (2026-12-17)

- **What:** Tauri's updater and process plugins (as in OmniPacket). At launch Cadenze reads `latest.json` from `github.com/infosecmonkey/Cadenze/releases/latest/download/`, and if a newer version is there shows a card (top right): "Update and restart" or "Later". Settings → Updates has the switch, "Check now" and the current version. Downloads are verified against the public key in `tauri.conf.json` before install. Your choices: on at launch with a switch; a failed check at launch stays silent (offline, or no release yet), a failed "Check now" shows why. This is the only network call besides cloud AI and SMTP, and it sends nothing about you or your meetings. The E2E bridge (a plain browser) never checks.
- **Setting:** `check_updates` (default on; older settings files without it get on).
- **Mac release (your choices: universal, notarized with your existing TubeDeck-notary profile through `NOTARY_PROFILE`):** `scripts/release-macos.sh` builds `--target universal-apple-darwin`, makes and notarizes the DMG, staples the app as well, then tars it as the update package, signs that with `tauri signer sign` and writes `latest.json` with the same entry for `darwin-aarch64` and `darwin-x86_64`. Stapling before packing means an updated app passes Gatekeeper offline too. The updater key's password is typed into the script's prompt, never stored, and never passes through me. The key file is `UPDATER_KEY` (default `~/.tauri/cadenze-updater.key`; yours is still `fortimeeting-updater.key`).
- **Windows and Linux:** built by the release workflow into the same draft (macOS removed from it, since the script makes the Mac build). `includeUpdaterJson: false` so the workflow never replaces the script's `latest.json`. They aren't offered updates yet: that would need the private key in GitHub secrets, which you'd add yourself.
- **Release notes:** `docs/releases/v<version>.md`, used for the GitHub release and the update card's notes.
- **Version:** 0.2.0 for the first Cadenze release.

## Windows and Linux updates (2026-12-17)

- **What:** the release workflow now builds with `createUpdaterArtifacts`, signs each installer with the updater key from the Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (which you add; the key never passes through me), and adds its entries to the release's `latest.json` (`includeUpdaterJson`). The plain `windows-x86_64` entry is the `.exe` (`updaterJsonPreferNsis`), installed in passive mode; `-msi`, `-nsis`, `-deb`, `-rpm` and `-appimage` entries let each install update with its own kind. `.deb` and `.rpm` ask for an administrator password when installing.
- **Without the secret:** the workflow stops with a clear error instead of shipping installers that can't update.
- **One latest.json:** tauri-action merges into an existing `latest.json` on the draft, and `release-macos.sh` now does the same (its darwin entries replace only those). The script also waits for the tag's release run to finish before uploading, so the two never write at the same moment.
- **Release notes:** the workflow uses `docs/releases/<tag>.md` as the release body, the same file the Mac script uses.
- **0.2.0 installs:** Windows and Linux copies of 0.2.0 already contain the updater and the public key, so they pick up the first release that has their entries.

## One-off meetings (2026-12-17)

- **What:** a meeting that isn't part of a series. Your choices: it belongs to a customer; it shows in a "One-off meetings" folder under the customer in the sidebar (newest first, older ones folded by year like a series' meetings) and in a list on the customer page; its open tasks stay with it and show on the customer, and **Make it a series** turns it into the first meeting of a new series so they carry forward.
- **How:** each one-off keeps a hidden series of its own (`meeting_series.one_off = 1`, migration 0014, cadence OneOff, named after the meeting). Everything that hangs off a series (roll call people, distribution, teams, task keys, minutes, action items, bundles, backups) works unchanged, and making it a series is just clearing the flag and setting a name and cadence. The alternative, a meeting with no series (`series_id` nullable), would have touched tasks, teams, distribution, dashboards, bundles and the minutes, with every query growing a second path.
- **Rules:** a title is required (there's no series name to fall back on); renaming the meeting renames its hidden series (the minutes' file name uses it); it can't get a second meeting until it's a series; deleting it deletes its hidden series, tasks included. The minutes header reads "Customer · One-off meeting".
- **Where its settings live:** "One-off meeting" above the meeting title (where a series name would be) opens the series page in a one-off form: people, minutes recipients, teams, goals and intent; no cadence, meeting list, dashboard or "New meeting", and **Make it a series** in place of Edit. Old bundles without the column import as regular series.
- **Not changed:** the existing "One-off" cadence for a series stays; it's simply a series that happens to have one meeting.

## Mac update package without macOS metadata (2026-12-17)

- **What happened:** the 0.2.1 update failed on the Mac with "failed to unpack `._Cadenze.app`". macOS's `tar` stores extended attributes (here `com.apple.provenance`) as AppleDouble `._` entries, and the updater refuses to unpack them.
- **Fix:** `release-macos.sh` packs with `COPYFILE_DISABLE=1 tar --no-mac-metadata --no-xattrs` and stops if the archive still holds a `._` entry. `REPACK=1` re-packs and re-signs the update package of an app that's already built and notarized, and replaces only that package, its signature and the Mac entries in `latest.json` on the release (the DMG stays). Used to repair 0.2.1 in place.

## People button in the meeting header (2026-12-17)

- **Why:** testing 0.2.2, you couldn't find where to add a one-off's participants: the grey "One-off meeting" link above the title doesn't read as a button, and the sidebar folder only opens and closes.
- **What:** a **People** button next to Minutes in every meeting's header opens the same picker as the series page (role per contact, "Gets minutes"), and the roll call reloads after saving. For a one-off it's titled "Meeting people" and its roles read "Not in meeting". In a series meeting it edits the series' people, as the series page does.

## Project website (2026-12-17)

- **What:** `website/`, a static site in the brand kit's navy and gradient: a landing page and a 15-page user manual built from `docs/manual/*.md` by `npm run site` (marked, a dev-only dependency), following the Net3PO site's pattern.
- **Downloads** link to `releases/latest` rather than a file, because file names carry the version; the page names the file to pick for each system.
- **No tracking and no network requests:** no web fonts, analytics or CDN, and no inline scripts or styles, so a strict Content-Security-Policy works. The hero shows an HTML mockup of the meeting screen with fictional names rather than a screenshot of real data.

## Sync groundwork (2026-12-24)

- **What:** phase 1 of `docs/design/sync.md`. Migration 0015 adds `sync_state`, `sync_outbox` and three triggers on every data table; `src/sync.rs` turns sync on and off, lists queued rows and acknowledges them; `src/rows.rs` holds the row code that bundles and sync share. Sync stays off and there is no UI yet.
- **Triggers, not domain code:** every write path (commands, CSV and bundle imports, merges, sample data) is covered without remembering to call anything.
- **`updated_at` never goes backwards:** an update that would leave it equal or earlier is stamped `max(now, previous + 1 ms)`, so "newer wins" holds even with a clock that steps back. Side effect: a bundle import that takes an older row ("Take theirs") now stamps it as changed at import time, which is right for sync: the import is a new decision on this device.
- **Recordings don't sync**, only transcripts. Each recording stays on the device that made it.
- **Rule for new tables:** add them to `rows::TABLES` and give them the sync triggers in their migration; tests fail otherwise.

## Sync server (2026-12-24)

- **What:** phase 2 of `docs/design/sync.md`: `sync-server/`, a separate crate and binary (`cadenze-sync`) with axum and SQLite. It shares no code with the app, so the app's dependencies are unchanged.
- **Private by default:** it listens on 127.0.0.1 and is published to the tailnet with `tailscale serve`. It won't start on a public address without `--public`.
- **Two layers of sign-in:** the tailnet, plus a per-device token from a one-time enrolment code. Only hashes are stored. The token is pinned to the Tailscale login that enrolled it, when `tailscale serve` passes one.
- **It runs as a fixed `cadenze-sync` system user rather than systemd's DynamicUser,** so management commands run as that user (`sudo -u cadenze-sync ...`) and never leave root-owned database files behind.
- **No file garbage collection:** the server can't see which files rows refer to, so it keeps them all.

## Sync engine (2026-12-24)

- **What:** phase 3 of `docs/design/sync.md`. `src/sync/` now has `crypto`, `client` and `engine`, plus `set_up` and `join`. There are no screens yet, so nobody can turn sync on.
- **New dependencies:**
  - `chacha20poly1305`: RustCrypto's XChaCha20-Poly1305, as named in the approved design.
  - `sha2`, `base64` and `getrandom`: already in the dependency tree through other crates, now used directly.
  - The `cadenze-sync` server crate, as a dev-dependency only, so tests sync real databases through the real server.
- **Pairing phrase:** base32 with a checksum, rather than 24 words. No word list to ship, and it's pasted more often than typed.
- **Clash rule:** the lower UUID keeps a unique key, and only the device that made the losing row changes it. Every device converges without a central decision, and nobody else's row is ever renumbered on them.
- **Held rows** (`sync_held`, migration 0016): rows that can't be applied yet wait and are retried each round, instead of stopping sync.

## Sync screens and background sync (2026-12-24)

- **What:** phase 4 of `docs/design/sync.md`: Settings → Sync, a sidebar status line, and a round every minute in the background.
- **Credentials:** the device token and the sync key live in the system keychain, never in the database or settings.json.
- **Joining with existing data:** merges after an automatic backup, rather than a review screen. The clash rules already settle what that screen would show, and anything they can't settle is listed under "Waiting to sync" with a Discard button.
- **Meetings started on another device** are tracked through a table that isn't synced (`meeting_here`), so this device never stops another one's running meeting on close or relaunch.
- **Restoring a backup on a synced device** catches it up with the server (newest edit wins, as everywhere), instead of rolling every Mac back. Rolling back for good means turning sync off first. This keeps devices from silently disagreeing.

## Minutes PDFs in sync (2026-12-24)

- **What:** phase 5 of `docs/design/sync.md`. Minutes PDFs sync, encrypted. Recordings still don't.
- **Each report row carries its PDF's SHA-256.** Devices know what to fetch and can check what arrived. Old reports get their hash on the first round on the device that has the file.
- **Blobs are stored under a keyed hash** of the SHA-256, not the hash itself, so the server learns nothing from matching names.
- **PDFs go up before the rows that point at them,** so another Mac rarely sees a report without its file. When it does, the report says the PDF is on its way.

## Sync hardening (2026-12-24)

- **Offline is its own error kind** (`AppError::Offline`). It shows as "Offline · changes wait", not as a problem, and rounds back off up to 5 minutes. Focusing the window or stopping a meeting syncs at once.
- **Pushes are split by size,** and a single row too large for the server is left out and reported, so it can't block everything behind it.
- **Server blobs aren't garbage-collected.** The server can't know which files are still needed, and the volume is tiny. Deleting minutes by mistake would be far worse than keeping a few megabytes.
- **Settings don't sync** in this first version.


## Search inside meetings (2026-12-29)

- **What:** phase 1 of `docs/design/meeting-chat.md`: a Chat panel in the meeting that searches tasks, updates, notes, decisions, AI summaries and transcripts. Asking a model comes in phase 2.
- **SQLite FTS5**, already compiled into the bundled SQLite, so there's no new dependency. The index (`search_doc`, `search_fts`, `search_dirty`) is local derived data: not synced, not in `rows::TABLES`, and excluded from the table checks.
- **Triggers index each row's own text.** Whether its meeting, task, series or customer is still live is checked at search time, so deleting a meeting or merging a task needs no extra index work.
- **Transcripts are chunked in Rust, lazily.** A trigger marks the meeting in `search_dirty`, and each search re-chunks the marked ones first. Chunks are about 60 seconds or 150 words, with the `[mm:ss]` stamp kept as a time and left out of the text.
- **Typed text is never passed through as FTS5 syntax.** Each word becomes a quoted prefix. If no passage has every word, the search falls back to any word, and the panel says so.
- **Ranking is plain BM25,** then newer meeting first. The design's recency boost was left out until it's shown to matter.

## Showing action items (2026-12-29)

- **The Minutes page shows everyone's action items,** with the same content as the emails, so they can be reviewed or shown on screen before sending.
- **The action items PDF is a view, not a record.** It's written to `media/action-items/<meeting>/` and overwritten each time, with no version row and no sync. Versions and send history stay with the emails, which are already logged per person.
- **Both PDFs share one Typst renderer** (`report/pdf.rs`), each with its own template.

## Due times on tasks (2026-12-29)

- **A separate `due_time` column** ("HH:MM", local), next to `due_date`. Existing dates keep their meaning, and older app versions syncing with this one simply don't see the time.
- **The default time is written onto the task** when a due date is set, rather than applied when reading. Settings don't sync, so reading it later could make the same task late at different times on different Macs.
- **Existing tasks aren't back-filled.** Rewriting every task would send them all through sync again. A task with no time is due at the end of its day, as before.
- **Delayed** now means the due date and time have passed, not that the day is over.

## Next steps on tasks (2026-12-29)

- **A synced table, `task_step`:** text, done, and `converted_task_id` once made into a task. Text only: an owner and a due date come with making it a task.
- **Making a step a task keeps the step,** crossed out, linking to the new task. The new task's description names the task it came from, so the link works both ways.
- **The new task is created in the meeting you're in** (it must be the same series), so it shows in that meeting's feed and minutes as new.
- **Merging moves open steps** to the task merged into. Done and converted steps stay with the merged-away task, in its history.
- **Open steps go out with action items** and are searchable.

## Help panel: the manual inside the app (2026-12-29)

- **What:** **Help** in the sidebar, **Cmd+?** or **F1** opens the user manual (`docs/manual`) in a panel beside the screen, at that screen's page (`helpFor` in `src/lib/help.ts`), or a more specific one while a task or Chat is open. Moving to another screen moves Help with it.
- **One source:** the pages are built into the binary with `include_str!` (`src-tauri/src/help.rs`) and rendered with `marked`, which moved from a dev to a runtime dependency (it was already used for the website). The manual is the app's own text, so it's rendered as HTML; links to other pages stay in the panel and web links open in the browser (`open_link`, http(s) only).
- **Search:** sections (split at `##` and `###`) go in an FTS5 table, `search_help` (migration 0022), rebuilt when the built-in manual's hash differs from the one indexed. It's local derived data like the meeting index. Chat's search shows matching sections under the results ("From the manual"), so application questions are answered too.

## Asking in Chat (2026-12-29)

- **What:** phase 2 of `docs/design/meeting-chat.md`. `src-tauri/src/ask.rs`: search words from a model, a search in the chosen scope (up to 9 meeting passages plus manual sections, 12 at most), a prompt with only those passages, and the answer with its citations checked: a number that isn't a passage is removed.
- **Search words come from a local or private model.** When the answer is from a cloud provider, Ollama on this Mac (if set up) still picks the search words, so the question never goes to the cloud on its own first; without Ollama the question's own words are used. **See what will be sent** returns the search words too, and asking after it reuses them, so what was shown is exactly what's sent.
- **A cloud model is never remembered** as the Chat choice; only Search only or Ollama is. Picking a cloud provider is a choice made each time Chat opens, as the design's "chosen per question" asks.
- **No streaming yet.** Answers are short and the providers' streaming formats differ; the panel shows "Thinking…" with a Stop button that discards the answer. Streaming can be added to `ai::send` later without changing the panel's flow.
- **Tuned requests:** temperature 0.1 for Ollama, effort low and 4,000 output tokens for Claude. The prompt is editable in Settings → AI (**Chat question prompt**, `ai.ask_template`).
- **Nothing is stored:** questions and answers live in the open panel only.
- **Chat stays in the meeting for now.** The design's open question about Chat on the customer and series pages is left for later; Help covers every screen.
