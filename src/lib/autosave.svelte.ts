import { errorMessage } from './types';
import { toast } from './state.svelte';

export type SaveState = 'idle' | 'pending' | 'saving' | 'saved' | 'error';

/**
 * Debounced save for text fields: `schedule()` on every keystroke, `flush()`
 * on blur or close. Only the latest scheduled save runs.
 */
export class Autosave {
  state = $state<SaveState>('idle');
  private timer: ReturnType<typeof setTimeout> | undefined;
  private pending: (() => Promise<unknown>) | undefined;

  constructor(private delay = 600) {}

  schedule(save: () => Promise<unknown>) {
    this.pending = save;
    this.state = 'pending';
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.delay);
  }

  /** Saves immediately (used for selects and checkboxes too). */
  async now(save: () => Promise<unknown>) {
    this.pending = save;
    await this.flush();
  }

  async flush() {
    clearTimeout(this.timer);
    const save = this.pending;
    this.pending = undefined;
    if (!save) return;
    this.state = 'saving';
    try {
      await save();
      this.state = this.pending ? 'pending' : 'saved';
    } catch (e) {
      this.state = 'error';
      toast.error(errorMessage(e));
    }
  }
}
