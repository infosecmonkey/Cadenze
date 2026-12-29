# Backups, handoff and CSV

> Automatic backups to folders you choose, handing a customer or series to a colleague, and importing tasks from CSV.

## Backups

Open **Settings → Backups** and add one or more folders: Dropbox, iCloud Drive, OneDrive, a NAS. Cadenze writes a zip of the database and the minutes PDFs there:

- once a day,
- when a meeting stops,
- when the app closes,
- before every import.

To restore, pick a backup on the same screen. The app restarts on the restored data; your current data is backed up and set aside first, so nothing is lost.

## Handoff to a colleague

**Export…** on a series or a customer writes a `.cadenze` file. Your colleague imports it from Home, **Settings → Handoff → Import a Cadenze bundle…**, or Cmd+K → "Import a Cadenze bundle". Before anything is written, Cadenze shows any differences with what they already have, so a handoff can go back and forth without duplicates. `.fmeet` files from FortiMeeting import too.

## CSV import

- **Tasks for a series:** **Import CSV** on the series page.
- **Tasks or notes for a meeting:** Cmd+K → "Import tasks or notes from CSV".

Download the template from the same dialog; it shows the columns Cadenze expects. A `due_date` can carry a time, like `2026-11-05 14:30`; without one, it gets the default due time from **Settings → Tasks**.
