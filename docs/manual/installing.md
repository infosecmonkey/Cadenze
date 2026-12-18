# Installing and updating

> Download Cadenze for macOS, Windows or Linux from GitHub, install it, and keep it up to date.

Every version is published on the [GitHub Releases page](https://github.com/infosecmonkey/Cadenze/releases/latest). Open the newest release and download the file for your computer from its **Assets** list.

| Computer | File | Notes |
|---|---|---|
| Mac (Apple Silicon or Intel), macOS 13 or later | `Cadenze_<version>_universal.dmg` | Signed and notarized by Apple |
| Windows 10 or 11 (64-bit) | `Cadenze_<version>_x64-setup.exe` or `Cadenze_<version>_x64_en-US.msi` | Not code-signed yet |
| Linux, Debian or Ubuntu | `Cadenze_<version>_amd64.deb` | |
| Linux, Fedora or RHEL | `Cadenze-<version>-1.x86_64.rpm` | |
| Linux, any distribution | `Cadenze_<version>_amd64.AppImage` | No install needed |

Ignore the `.sig`, `.tar.gz` and `latest.json` files. Cadenze uses them to update itself.

## macOS

1. Open the `.dmg`.
2. Drag **Cadenze** onto **Applications**.
3. Open Cadenze from Applications or Launchpad.

The app is signed and notarized, so macOS opens it without warnings. The first time you record, macOS asks for microphone access, and for **Screen & System Audio Recording** so the other side of a Teams or Zoom call is recorded too. See [Recording and transcripts](recording-and-transcripts.md).

## Windows

1. Run the `-setup.exe` (or the `.msi` if your company prefers MSI packages).
2. Windows SmartScreen may say it protected your PC, because the installer isn't code-signed yet. Click **More info**, then **Run anyway**.
3. Open Cadenze from the Start menu.

## Linux

- **Debian or Ubuntu:** `sudo apt install ./Cadenze_<version>_amd64.deb`
- **Fedora or RHEL:** `sudo dnf install ./Cadenze-<version>-1.x86_64.rpm`
- **AppImage:** `chmod +x Cadenze_<version>_amd64.AppImage`, then run it.

## Updates

When Cadenze starts, it checks GitHub for a newer version. If there is one, a card in the top right offers **Update and restart** or **Later**. The update is downloaded, its signature is checked against the key built into the app, and Cadenze restarts on the new version. Your data isn't touched.

- To check yourself, open **Settings → Updates → Check now**. The same card shows your current version.
- To stop the check at launch, turn off **Check for updates when Cadenze starts**. You can still use **Check now**.
- On Linux, the `.deb` and `.rpm` updates ask for an administrator password. The AppImage updates itself.

## Coming from FortiMeeting

Cadenze was called FortiMeeting until December 2026. The first time Cadenze starts, it moves FortiMeeting's data into its own folder, so your customers, meetings and minutes carry over. Passwords and API keys move from the Keychain the first time they're used (macOS may ask once). Old backups and `.fmeet` handoff files still open in Cadenze.

## Building it yourself

The source is on [GitHub](https://github.com/infosecmonkey/Cadenze). The README there lists the prerequisites (Rust, Node.js, CMake) and the build, test and release commands.
