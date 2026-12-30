# Privacy and data

> Where Cadenze keeps your data and when it uses the network.

## Your data stays on your computer

Cadenze keeps everything in a local SQLite database: customers, contacts, meetings, tasks, notes, decisions, transcripts and minutes. Recordings and PDFs are files next to it. There's no Cadenze account and no telemetry, and no server unless you run your own for [sync](sync.md).

| System | Data folder |
|---|---|
| macOS | `~/Library/Application Support/app.cadenze.desktop/` |
| Windows | `%APPDATA%\app.cadenze.desktop\` |
| Linux | `~/.local/share/app.cadenze.desktop/` |

Passwords and API keys are kept in the system keychain, never in the database.

## When Cadenze uses the network

Only for things you turn on or start:

- **AI summaries with a cloud provider:** the meeting text goes to the provider you chose, only when you press **Summarize with**. **See what will be sent** shows it first. Ollama keeps it on your own hardware.
- **Asking in Chat with a cloud provider:** your question and the passages that search found (not whole meetings) go to the provider you picked, only when you press Enter with it picked. **See what will be sent** shows them first. With Ollama, or **Search only**, nothing leaves your hardware.
- **SMTP:** sending minutes through your mail server.
- **Sync, if you set it up:** your data goes to your own sync server, encrypted on this Mac first with a key only your Macs have. Minutes PDFs sync the same way; recordings don't. See [Sync between your Macs](sync.md).
- **Whisper models:** downloaded once, when you choose one.
- **Update check:** at launch, Cadenze reads the latest release information from GitHub. Turn it off in **Settings → Updates**.

Transcription runs on your computer. Recordings never leave it.

## Sharing

Data leaves your computer only in files you make: minutes PDFs, `.cadenze` handoff files and backups in folders you choose.
