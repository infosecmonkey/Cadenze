# cadenze-sync

The server side of syncing Cadenze between your own devices. It stores an ordered log of **encrypted** row changes and encrypted files; it can't read any of your data. The design is in [`docs/design/sync.md`](../docs/design/sync.md).

**Status:** the server is built (phase 2). The app doesn't talk to it yet (phase 3), so there's nothing to set up until then. These are the steps for when it does.

## How it's reached

```
your Macs ── Tailscale ──► server: tailscale serve (HTTPS :443) ──► cadenze-sync on 127.0.0.1:8787
internet ───────────────► nothing (the firewall drops it)
```

`cadenze-sync` only listens on `127.0.0.1`. `tailscale serve` publishes it to your tailnet with a real HTTPS certificate, at `https://<server-name>.<tailnet>.ts.net`. It refuses to start on an address reachable from the internet unless you pass `--public`, which you shouldn't need.

## Install on a Linux server (Debian or Ubuntu)

You need Tailscale already running on the server, and SSH access.

### The quick way: the install script

```sh
curl -fsSLO https://raw.githubusercontent.com/infosecmonkey/Cadenze/main/sync-server/deploy/install.sh
less install.sh                     # read it first
sudo bash install.sh --firewall     # leave off --firewall to skip ufw
```

It does steps 1 to 4 below:
- installs build tools, plus Rust in `/opt/cadenze-sync` (not system-wide)
- builds the server and installs the service
- checks the service answers
- runs `tailscale serve`
- with `--firewall`, sets up ufw

At the end it prints the server address to enter in Cadenze. Run it again any time to update to the latest code.

Other options:
- `--ssh-tailscale-only`: with `--firewall`, closes public SSH. Use it only once you can already SSH over Tailscale.
- `--ref <tag>`: builds a specific version.

### Or by hand

### 1. Build it

On the server:

```sh
sudo apt-get install -y build-essential curl git
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
. "$HOME/.cargo/env"
git clone https://github.com/infosecmonkey/Cadenze.git
cd Cadenze/sync-server
cargo build --release
sudo install -m 0755 target/release/cadenze-sync /usr/local/bin/
```

To update later: `git pull && cargo build --release`, run the `install` line again, then `sudo systemctl restart cadenze-sync`.

### 2. Run it as a service

```sh
sudo useradd --system --home /var/lib/cadenze-sync --shell /usr/sbin/nologin cadenze-sync
sudo cp deploy/cadenze-sync.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now cadenze-sync
systemctl status cadenze-sync          # should say active (running)
curl -s http://127.0.0.1:8787/v1/health
```

The service runs as its own `cadenze-sync` user, which can only write to `/var/lib/cadenze-sync`. That folder holds everything: `sync.db` and `blobs/`.

### 3. Publish it on your tailnet

```sh
sudo tailscale serve --bg 8787
tailscale serve status                 # shows https://<server-name>.<tailnet>.ts.net
```

If Tailscale asks you to turn on HTTPS certificates for the tailnet, do that in the admin console under **DNS → HTTPS Certificates**.

From one of your Macs, `curl https://<server-name>.<tailnet>.ts.net/v1/health` should answer `{"ok":true,...}`.

### 4. Close the public side

The service already listens only on `127.0.0.1`. Belt and braces, with `ufw`:

```sh
sudo ufw default deny incoming
sudo ufw default allow outgoing
sudo ufw allow in on tailscale0
sudo ufw allow 22/tcp                  # or leave this out and SSH over Tailscale only
sudo ufw enable
```

Also check your hosting provider's own firewall panel, if it has one: nothing for Cadenze needs to be open to the internet.

### 5. Optional: limit who on the tailnet can reach it

In the Tailscale admin console's access controls, tag the server (for example `tag:cadenze-server`). Then allow only your own devices to reach port 443 on it:

```json
"grants": [
  { "src": ["autogroup:member"], "dst": ["tag:cadenze-server"], "ip": ["443"] }
]
```

Keep whatever rule you use for SSH.

## Add a device

On the server, for each Mac:

```sh
sudo -u cadenze-sync cadenze-sync add-device "Office Mac"
```

This prints a code like `K7QM-2XPA-9DWF`. Enter it in Cadenze on that Mac within 24 hours (Settings → Sync, once phase 4 adds that screen). It works once. The Mac gets its own token, kept in its Keychain.

Run management commands as the service's user (`sudo -u cadenze-sync`), so every file in `/var/lib/cadenze-sync` stays owned by it. They're safe to run while the service is running. (`/var/lib/cadenze-sync` is the default data folder.)

## Manage devices

```sh
sudo -u cadenze-sync cadenze-sync devices          # names, last sync
sudo -u cadenze-sync cadenze-sync revoke "Old laptop"
```

A revoked device can't sync any more. Its own copy of your data stays on it. If it was lost or stolen, also remove it from your tailnet. Phase 3 will add rotating the encryption key.

## What the server knows

- Device names, enrolment times and when each last synced.
- For each change: which table it touches (such as `task`), the row's UUID, which device sent it, when, and how big it is.
- Encrypted rows and files, which it can't decrypt without the key on your Macs.

It never sees customer names, meeting content, transcripts or your API keys.

## Backups

Each Mac has the full data and keeps making its own backups, so the server isn't the only copy. If you want a server backup anyway, copy `/var/lib/cadenze-sync` while the service is stopped, or use `sqlite3 sync.db ".backup ..."` while it runs. It's all ciphertext.

## API (for the app)

All requests except `health` and `enroll` need `Authorization: Bearer <token>`.

| Method and path | Does |
|---|---|
| `GET /v1/health` | `{"ok": true, "version": ...}` |
| `POST /v1/devices/enroll` `{code}` | Trades a one-time code for `{device_id, device_name, token}` |
| `POST /v1/changes` `{schema, changes: [{client_change_id, table, row_id, nonce, ciphertext}]}` | Stores up to 500 changes, returns `{accepted: [{client_change_id, seq}]}`. Retries are idempotent |
| `GET /v1/changes?since=N&limit=M` | Other devices' changes after `N`, in order, with `next_since` and `more` |
| `PUT /v1/blobs/<sha256>` | Stores an encrypted file (up to 64 MB). 201 if new, 200 if already there |
| `GET /v1/blobs/<sha256>` | The encrypted file |

The server drops changes that newer changes to the same row replace, once every active device has pulled past them. This runs daily, or on demand with `cadenze-sync compact`.

## Develop

```sh
cd sync-server
cargo test
cargo run -- --data /tmp/cadenze-sync serve --listen 127.0.0.1:8787
```
