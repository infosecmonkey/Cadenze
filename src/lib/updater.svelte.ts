// App updates from GitHub Releases. At launch (unless turned off in Settings)
// and from Settings → Updates, the app reads latest.json from the latest
// published release; drafts never reach anyone. The download is verified
// against the public key built into the app before it is installed.

import { getVersion } from '@tauri-apps/api/app';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';

/** The E2E bridge runs the UI in a plain browser, with no Tauri to ask. */
const inApp = !import.meta.env.VITE_E2E_BRIDGE;

export type UpdateStatus = 'idle' | 'checking' | 'current' | 'available' | 'installing' | 'error';

class Updates {
  status = $state<UpdateStatus>('idle');
  current = $state('');
  version = $state('');
  notes = $state('');
  error = $state('');
  downloaded = $state(0);
  total = $state(0);
  /** The banner was closed for this run. */
  dismissed = $state(false);
  #pending: Update | null = null;

  async loadVersion() {
    if (inApp && !this.current) this.current = await getVersion().catch(() => '');
  }

  /** `manual`: the user asked, so a failure is shown instead of kept quiet. */
  async check(manual: boolean) {
    if (!inApp || this.status === 'checking' || this.status === 'installing') return;
    this.status = 'checking';
    this.error = '';
    try {
      void this.loadVersion();
      const u = await check({ timeout: 20_000 });
      this.#pending = u;
      if (u) {
        this.version = u.version;
        this.notes = (u.body ?? '').slice(0, 5_000);
        this.dismissed = false;
        this.status = 'available';
      } else {
        this.status = 'current';
      }
    } catch (e) {
      // Offline, or no release yet: nothing to tell anyone at launch.
      this.status = manual ? 'error' : 'idle';
      this.error = String(e);
    }
  }

  /** Download, verify and install the update, then restart. */
  async install() {
    if (!this.#pending) return;
    this.status = 'installing';
    this.downloaded = 0;
    this.total = 0;
    try {
      await this.#pending.downloadAndInstall((ev) => {
        if (ev.event === 'Started') this.total = ev.data.contentLength ?? 0;
        else if (ev.event === 'Progress') this.downloaded += ev.data.chunkLength;
      });
      await relaunch();
    } catch (e) {
      this.status = 'error';
      this.error = String(e);
    }
  }
}

export const updates = new Updates();
