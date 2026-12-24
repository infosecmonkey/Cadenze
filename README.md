# Cadenze

**Meet. Capture. Assign. Follow Up.** · [www.cadenze-meet.com](https://www.cadenze-meet.com)

A desktop app for running recurring and one-off customer meetings. It keeps your customers, contacts and meeting series; runs the meeting with roll call, tasks, notes and decisions; records and transcribes it; and produces PDF minutes you can email. Everything stays on your machine in a local SQLite database. Only the optional cloud AI summaries and SMTP sending use the network.

See `CLAUDE.md` for the full brief and `docs/DECISIONS.md` for design decisions.

**Status:** All six phases are built: foundation, meeting workspace, reports and dashboard, import/export/backup, audio and AI (with system audio), and packaging (signed macOS build, Windows/Linux via GitHub Actions, first-run welcome, sample data).

## Prerequisites

- Rust stable (1.94 or newer) with `rustfmt` and `clippy`
- Node.js 22+ and npm
- macOS: Xcode Command Line Tools
- CMake (`brew install cmake`), used to build whisper.cpp and libopus

## Setup

```sh
npm install
```

## Run

```sh
npm run tauri dev
```

To use a throwaway database instead of your real profile:

```sh
CADENZE_DATA_DIR=/tmp/cadenze-scratch npm run tauri dev
```

By default, data lives in the app data directory under `profiles/default/cadenze.db` (on macOS: `~/Library/Application Support/app.cadenze.desktop/`).

**Coming from FortiMeeting:** Cadenze is the same app, renamed. The first time it starts, it moves FortiMeeting's data folder (`app.fortimeeting.desktop`) into its own, renames the database, and takes your company name from your own contacts. Passwords and API keys move from the Keychain the first time they're used (macOS may ask once). After that, FortiMeeting itself opens empty. Old backups and `.fmeet` files still open in Cadenze.

**Careful in development:** `npm run tauri dev` uses the real app data folder too, so a dev build moves your FortiMeeting data on its first run. Use `CADENZE_DATA_DIR` until you're ready to switch.

## Test and lint

```sh
# Rust: format, lint, unit tests
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# Frontend: eslint + svelte-check, unit tests
npm run lint
npm test

# End-to-end (WebKit). First time only: npx playwright install webkit
npm run test:e2e
```

The E2E suite starts two servers itself: the dev-only bridge (`cargo run --example e2e_bridge`, port 1430) and Vite (port 1425). The bridge uses a fresh temporary database each run.

## Recording, transcripts and AI summaries

- Press **Record** in a running meeting. The first time in a series you're reminded to tell everyone (all-party consent states). Audio stays on this Mac as compact Opus files.
- On macOS, the call itself (Teams/Zoom remote voices) is recorded as a second track, so the transcript labels lines as you or "Remote". macOS asks once for Screen & System Audio Recording permission; turn it off in Settings → Transcription. Headphones give the cleanest separation.
- When the meeting stops, it's transcribed on this Mac with Whisper (download the model once in Settings → Transcription; `small.en` by default).
- **FluidVoice (no MacWhisper Pro needed):** record the call with FluidVoice's meeting recorder (FluidMeet), with FluidVoice's Local API turned on in its settings. Then press **From FluidVoice** on the meeting's Transcript card. Cadenze suggests the recording that overlaps the meeting and imports its transcript with speaker names and times. Your voice is labelled with your first name, and anyone FluidVoice couldn't name appears in **Who's who**. Settings → Transcription shows whether FluidVoice is answering and holds its port (47733 by default).
- To label each speaker, choose **MacWhisper** under Settings → Transcription → Engine. Cadenze still records; MacWhisper makes the transcript using the model selected in its app. Then use **Who's who** on the Transcript card to put real names on each voice before summarizing.
- On the Minutes page, **Summarize with** Claude, OpenAI, Gemini, Azure OpenAI, Ollama on this Mac, or Ollama on another machine (e.g. a home server over Tailscale; set its name, address and model in Settings → AI, and run it with `OLLAMA_HOST=0.0.0.0`). "See what will be sent" shows the exact text first. API keys go in Settings → AI and are kept in the macOS Keychain.
- Real-hardware tests (opt-in): `cargo test -- --ignored record_one_second` (microphone) and, with a model and a 16 kHz WAV, `FM_WHISPER_MODEL=… FM_WHISPER_WAV=… cargo test -- --ignored whisper_transcribes_speech`.

## Your company and shared contacts

Settings → You → **Your company** names your side of every meeting (the **Internal** side) in contacts, roll call and the minutes. Left empty, it reads "Internal".


People you meet with across every account (you, your account manager) can be added once under **Shared with all customers** on any customer's Contacts page. To turn existing per-customer copies into one shared contact, use the share button on any copy; copies with the same email under other customers are merged into it.

## One-off meetings

For a meeting that isn't part of a series (a workshop, a kickoff, an escalation call), use **One-off meeting** on the customer's page. It's listed under the customer in the sidebar's **One-off meetings** folder and on the customer page. It works like any meeting: roll call, tasks with the customer's keys, notes, decisions, recording and minutes. **People** in the meeting's header picks who's in it and who gets the minutes (in any meeting, series or not); **One-off meeting** above its title opens its page with teams and goals. If it turns into regular meetings, **Make it a series** there makes it the first meeting of a new series, and its open tasks carry forward.

## Teams, merging and how people joined

- **Teams**: on a series page → Teams. Working groups for that series ("Server Team", "Security Team") with people from any side; a person can be in several, and each series has its own. Pick a team in a task's Assignees and it owns the task: everyone in it gets the task in their action items. A contact's Customer / Internal / Partner field is called **Side**.
- **Merge**: on a task, "Merge others into this…" (or "Merge into a task…" on a note, or ⌘K). The kept task keeps its key; the others close as "Merged into …" and their history is on its **History** tab, where "Send to main card" copies any entry into its updates.
- **How people joined**: in the roll call, each checked-in person shows in person, web meeting or phone, starting from the series' usual way (set in the series' Edit form). The minutes show it.

## Backups, handoff and CSV

- **Backups**: Settings → Backups. Add folders (Dropbox, iCloud Drive, OneDrive, a NAS...); Cadenze writes a zip of the database and PDFs there daily, when a meeting stops, when the app closes, and before every import. Restore from the same screen (the app restarts; your current data is backed up and set aside first).
- **Handoff**: "Export…" on a series or customer writes a `.cadenze` file. Your colleague imports it (Home, Settings or ⌘K → "Import a Cadenze bundle"); `.fmeet` files from FortiMeeting import too and reviews any differences before anything is written.
- **CSV**: "Import CSV" on a series (tasks) or ⌘K → "Import tasks or notes from CSV" in a meeting. Download the template from the same dialog.

## Minutes and sending

- After Stop, open **Minutes** from the meeting header: write an optional summary, check the preview, then **Generate PDF**. Every version is kept.
- **Send** offers: an Outlook draft with the PDF attached (default), direct SMTP, or recording a send you did another way. Every send is logged per recipient, so you can resend to anyone who missed it.
- Set your name/email (and optionally SMTP) in **Settings**. The SMTP password is stored in the macOS Keychain.
- PDFs live in `<profile>/media/reports/<meeting id>/`. Drafts live in `<profile>/media/drafts/`.
- To look at the PDF template without the app: `cd src-tauri && FM_DUMP_PDF=/tmp/minutes.pdf cargo test renders_a_pdf`

## Build and release

A release is a version tag plus a draft GitHub release that you publish when it looks right.

1. Set the version in `src-tauri/tauri.conf.json` (and `package.json`, `src-tauri/Cargo.toml`) and write `docs/releases/v<version>.md`. Commit and push.
2. `git tag v<version> && git push --tags`. `.github/workflows/release.yml` builds and signs the Windows (`.msi`, `.exe`) and Linux (`.deb`, `.rpm`, `.AppImage`) installers into a draft release, with their entries in `latest.json`.
3. On your Mac, run `scripts/release-macos.sh`. It waits for those builds to finish, then builds a universal app (Apple Silicon and Intel), signs it, makes and notarizes the DMG, and adds the DMG and the signed update package to the same draft, merging the Mac entries into `latest.json`.
4. Publish the draft on GitHub. Installed copies on macOS see the update from then on; drafts are never offered.

One-time setup on the Mac (nothing goes in the repo):

```sh
# notarization credentials, kept in the Keychain
xcrun notarytool store-credentials cadenze \
  --apple-id <your Apple ID> --team-id <team id> --password <app-specific password>

# the updater key; its .pub goes in tauri.conf.json → plugins.updater.pubkey
npx tauri signer generate -w ~/.tauri/cadenze-updater.key

# the same key for the Windows and Linux builds, as Actions secrets
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/cadenze-updater.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD   # asks for the password
```

Script options: `NOTARY_PROFILE=<name>` for a profile stored under another name, `UPDATER_KEY=<path>` for another key file, `NO_UPLOAD=1` to build without uploading, `SKIP_NOTARIZE=1` for a signed DMG only. It asks for the updater key's password (or reads `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) and signs with the first "Developer ID Application" certificate in your Keychain (override with `APPLE_SIGNING_IDENTITY`). Requires macOS 13+ on Apple Silicon, with the `x86_64-apple-darwin` Rust target (`rustup target add x86_64-apple-darwin`).

**Updates:** at launch (Settings → Updates can turn this off) Cadenze reads `latest.json` from the latest published release and offers to install a newer version, after checking its signature against the public key built into the app. All platforms update in place: macOS, Windows (`.exe` or `.msi`, whichever was installed) and Linux (`.AppImage`, `.deb` or `.rpm`; the packages ask for an administrator password).

`.github/workflows/ci.yml` runs every check on macOS, Linux and Windows for each push. System-audio capture is macOS-only; elsewhere recording uses the microphone.

**Sample data:** the welcome screen (no customers yet) or Settings → Sample data adds two fictional customers to explore or demo with. Delete those customers to remove it.

## Layout

```
src/                     Svelte 5 + TypeScript frontend
  lib/api.ts             typed wrappers for every Tauri command
  lib/types.ts           mirrors of the Rust structs
  lib/tree.ts            routes, sidebar tree and keyboard logic (pure, tested)
  lib/state.svelte.ts    app navigation and toasts
  lib/feed.ts            meeting feed building, filters, selection (pure, tested)
  lib/workspace/         meeting workspace: state, header, roll call, feed, drawers, entry bar
  lib/components/        sidebar, modal, badges, ...
  lib/forms/             create/edit dialogs
  lib/views/             one view per route
src-tauri/
  migrations/            numbered SQL migrations (never edit an applied one)
  src/domain/            business logic + unit tests (customer, contact, series, meeting,
                         roll_call, task, note, decision, workspace, nav)
  src/commands.rs        thin Tauri command layer
  src/report/            minutes content, Typst PDF (minutes.typ), email/drafts
  src/settings.rs        settings.json + keychain password
  src/audio/             mic + system audio capture, 16 kHz downmix, Ogg Opus files
  src/transcribe.rs      Whisper models and transcription
  src/macwhisper.rs      transcription through MacWhisper's mw command
  src/fluidvoice.rs      FluidMeet transcripts through FluidVoice's Local API
  src/speakers.rs        who's who: voices and names in a transcript
  src/ai.rs              summary prompt and the four providers
  src/media.rs           recording / transcription / summary orchestration
  src/db.rs              pool setup and migrations
  src/util.rs            ids, timestamps, validation
  examples/e2e_bridge.rs dev-only HTTP bridge for Playwright (never shipped)
e2e/                     Playwright flows
```

## Keyboard

Press `?` in the app for the full list (it's generated from `src/lib/shortcuts.ts`).

| Where | Keys |
|---|---|
| Anywhere | `Cmd/Ctrl+K` command palette, `?` shortcut help |
| Meeting | `T` task, `N` note, `D` decision, `U` update the selected task, `J`/`K` select, `E` expand, `Shift+E` expand all, `Enter` edit inline, `R` roll call, `Esc` close editor |
| Entry bar | `Enter` save, `Shift+Enter` save and open its editor (new line in notes), `Tab` to % complete |
| Pickers | type to search, `Enter` add (first person is primary), `Backspace` remove last |
| Sidebar | `↑` `↓` move, `→` expand / enter, `←` collapse / parent, `Home` `End`, `Enter` open |
| Dialogs | `Tab` / `Shift+Tab` move, `Enter` submit, `Cmd/Ctrl+Enter` submit from text areas, `Esc` cancel |

## Sync server

`sync-server/` is `cadenze-sync`, the optional server for syncing between your own devices: an encrypted change log reached only over Tailscale. Set it up with `sync-server/deploy/install.sh` (see its [README](sync-server/README.md)), then **Settings → Sync** in the app. How it works: `docs/design/sync.md`; how to use it: `docs/manual/sync.md`.

## Website

`website/` is the project site, [www.cadenze-meet.com](https://www.cadenze-meet.com): a static landing page plus the user manual, with logos from the brand kit. Its download buttons point to the latest GitHub release, so it doesn't change when a version ships. The manual is written in `docs/manual/*.md`; `npm run site` rebuilds `website/manual/` from it (the sidebar order is in `scripts/build-manual.mjs`). The site has no scripts beyond a small menu and OS-detection file, no trackers and no external assets, so any static host works (GitHub Pages, Netlify, an S3 bucket, or a plain web server).

## License

[MIT](LICENSE). Copyright (c) 2026 Manny Fernandez.
