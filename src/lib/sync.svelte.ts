import { api } from './api';
import { nav } from './state.svelte';
import type { SyncStatus } from './types';

/**
 * Sync status for the sidebar and Settings. Polls the backend (which syncs
 * on its own every minute); when another Mac's changes have been written
 * here, refreshes the sidebar and tells open screens to reload.
 */
class SyncWatch {
  status = $state<SyncStatus | null>(null);
  /** Bumped when other devices' changes arrived; open views reload on it. */
  changes = $state(0);
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seen: number | null = null;

  private lastNudge = 0;

  start() {
    if (this.timer !== undefined) return;
    void this.tick();
    // Back at the window (a laptop opened, say): sync now instead of waiting
    // for the next round, at most twice a minute.
    window.addEventListener('focus', () => {
      if (!this.status?.enabled || Date.now() - this.lastNudge < 30_000) return;
      this.lastNudge = Date.now();
      void api.syncNudge().then(() => setTimeout(() => void this.refresh(), 3_000));
    });
  }

  async refresh() {
    try {
      const s = await api.syncStatus();
      this.status = s;
      if (this.seen !== null && s.changes !== this.seen) {
        await nav.refresh();
        this.changes++;
      }
      this.seen = s.changes;
    } catch {
      // Status is best-effort; the next poll tries again.
    }
  }

  private async tick() {
    await this.refresh();
    // Faster while a round runs, so "Syncing…" clears promptly.
    const delay = this.status?.running ? 2_000 : this.status?.enabled ? 10_000 : 30_000;
    this.timer = setTimeout(() => void this.tick(), delay);
  }

  /** Runs a round now and returns once it's done. */
  async syncNow() {
    try {
      return await api.syncNow();
    } finally {
      await this.refresh();
    }
  }
}

export const syncWatch = new SyncWatch();
