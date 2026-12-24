# Sync between your Macs

> Keep Cadenze the same on each of your Macs through a small sync server that you run yourself. Optional, and off until you set it up.

Sync is for one person with several Macs: say, a desk Mac for most meetings and a laptop for travel. Everything is encrypted on your Mac before it leaves. The server only stores data it can't read, and it's reachable only from your own private network (Tailscale), not from the internet.

**What syncs:** customers, contacts, series, meetings, roll call, tasks and their updates, notes, decisions, transcripts and AI summaries, the minutes PDFs, and the history of minutes sent.
**What doesn't:** recordings (they stay on the Mac that made them) and Settings.

## 1. Run the server

You need a small Linux server (Debian or Ubuntu) that's on your Tailscale network. On it:

```sh
curl -fsSLO https://raw.githubusercontent.com/infosecmonkey/Cadenze/main/sync-server/deploy/install.sh
less install.sh
sudo bash install.sh --firewall
```

It builds and starts the server and publishes it on your tailnet. At the end it prints the **server address** to enter in Cadenze, e.g. `https://sync.your-tailnet.ts.net`. Run it again any time to update. More detail: `sync-server/README.md` in the repository.

## 2. Set up your first Mac

Use the Mac that has your data.

1. On the server, make a one-time code for it (valid for 24 hours):
   `sudo -u cadenze-sync cadenze-sync add-device "Office Mac"`
2. In Cadenze, open **Settings → Sync** and choose **Set up on this Mac**.
3. Enter the server address and the code, then **Set up sync**.
4. Cadenze shows your **pairing phrase**. Copy it into your password manager. It's the key to your synced data, and nobody, including the server, can recover it.

Everything on this Mac is then uploaded, in the background.

## 3. Join your other Macs

On each of the others:

1. Make a code for it on the server: `sudo -u cadenze-sync cadenze-sync add-device "Laptop"`.
2. **Settings → Sync → Join from another Mac**: enter the server address, the code and the pairing phrase.

If that Mac already has data of its own, it's merged with what's on the server: where both have the same record, the newer edit wins. Cadenze backs it up first.

## How it behaves

- **Sync runs every minute** while Cadenze is open, and right after a meeting stops. **Sync now** in Settings runs it at once.
- **The sidebar shows how it's going:** *Synced 2 min ago*, *Syncing…*, *Offline · changes wait*, or *Sync problem* (click it to see why).
- **Offline** (on a plane, Tailscale off): keep working. Changes wait on this Mac and go out once the server is reachable again. Coming back to the Cadenze window syncs right away.
- **Edits on two Macs:** the newer edit of a record wins. Deleting something deletes it everywhere.
- **Task numbers:** if two Macs both create `ACME-0042` while offline, the one made first keeps the number, and the other becomes the next free one. You're told when one of yours is renumbered.
- **A meeting running on another Mac** shows **Running on another Mac** in its header. You can follow along and add notes, and they sync. Recording stays on the Mac running the meeting. Closing Cadenze here doesn't stop it there.
- **Waiting to sync:** now and then a record can't be added yet: usually something it belongs to hasn't arrived, or both Macs created a contact with the same email, or a customer with the same short code. Settings → Sync lists these. Most clear on the next sync. **Discard** leaves that record on the other Mac only.
- **Minutes PDFs** follow a moment after their meeting. Until a PDF arrives, its version says *The PDF is on its way from your other Mac*.
- **Recordings** stay on the Mac that made them. Elsewhere the meeting shows *Recorded on another Mac*, and its transcript and summary are there as usual.
- **Very long transcripts:** a meeting whose transcript is over about 1.5 MB of text (dozens of hours) is too large to sync and stays on its Mac. **Sync now** tells you if that happens.
- **A newer Cadenze on another Mac:** its changes wait until you update this one. Nothing is lost.

## Restoring a backup on a synced Mac

After a restore, the Mac catches up with the server again. Newer edits from your other Macs, and from this one before the restore, come back. To go back to an older state for good, turn sync off on every Mac first.

## Turning sync off, and removing a Mac

**Turn off sync…** in Settings stops syncing on that Mac. Its data stays. To turn it back on, you need a new code and the pairing phrase.

For a lost or retired Mac, cut it off on the server: `sudo -u cadenze-sync cadenze-sync revoke "Laptop"`. Then remove it from your tailnet.
