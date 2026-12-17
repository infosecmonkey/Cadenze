<script lang="ts">
  import { tick } from 'svelte';
  import { KIND_STYLE } from '../components/TaskBadge.svelte';
  import type { EntryMode, WorkspaceState } from './state.svelte';

  let { w }: { w: WorkspaceState } = $props();

  let text = $state('');
  let percent = $state('');
  let busy = $state(false);
  let field: HTMLTextAreaElement | undefined = $state();

  const MODES: { mode: EntryMode; key: string; label: string; placeholder: string }[] = [
    { mode: 'task', key: 'T', label: 'Task', placeholder: 'New task title… (Enter opens its details)' },
    { mode: 'note', key: 'N', label: 'Note', placeholder: 'Write a note… (Shift+Enter for a new line)' },
    { mode: 'decision', key: 'D', label: 'Decision', placeholder: 'What was decided?' },
    { mode: 'update', key: 'U', label: 'Update', placeholder: 'Update on the selected task…' },
  ];
  const current = $derived(MODES.find((m) => m.mode === w.entryMode)!);
  const placeholder = $derived(
    w.entryMode === 'task' && w.multiTask ? 'Task title… (Enter adds it, then type the next)' : current.placeholder,
  );
  const target = $derived(w.selected?.kind === 'task' ? w.selected.task : null);

  // The workspace bumps entryFocus when T / N / D / U is pressed.
  $effect(() => {
    if (w.entryFocus) void tick().then(() => field?.focus());
  });

  // Grow with content, up to a few lines.
  $effect(() => {
    void text;
    if (!field) return;
    field.style.height = 'auto';
    field.style.height = `${Math.min(field.scrollHeight, 160)}px`;
  });

  async function submit(open: boolean) {
    const value = text.trim();
    let ok = false;
    busy = true;
    try {
      switch (w.entryMode) {
        case 'task':
          if (value) ok = await w.createTask(value, open);
          break;
        case 'note':
          if (value) ok = await w.createNote(value, false);
          break;
        case 'decision':
          if (value) ok = await w.createDecision(value, open, target ? [target.id] : []);
          break;
        case 'update': {
          if (!target) break;
          const pct = percent.trim() === '' ? null : Number(percent);
          if (pct !== null && (!Number.isInteger(pct) || pct < 0 || pct > 100)) break;
          if (!value && pct === null) break;
          ok = await w.addUpdate(target.id, value, pct);
          if (ok) percent = '';
          break;
        }
      }
    } finally {
      busy = false;
    }
    if (ok) text = '';
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      field?.blur();
      document.querySelector<HTMLElement>('[aria-label="Meeting feed"]')?.focus();
      return;
    }
    if (e.key !== 'Enter' || e.isComposing) return;
    // In notes, Shift+Enter is a new line; elsewhere it saves and opens details.
    if (e.shiftKey && w.entryMode === 'note') return;
    e.preventDefault();
    // A new task needs details, so Enter opens it, unless several are being
    // jotted down (multi-task entry). Shift+Enter does the other one.
    const open = w.entryMode === 'task' && !w.multiTask ? !e.shiftKey : e.shiftKey;
    if (!busy) void submit(open);
  }
</script>

<div class="border-t border-line bg-surface px-8 py-3">
  <div class="mb-2 flex items-center gap-1" role="tablist" aria-label="Entry type">
    {#each MODES as m (m.mode)}
      <button
        role="tab"
        aria-selected={w.entryMode === m.mode}
        class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium transition-colors {w.entryMode === m.mode ? 'bg-surface-2 text-fg' : 'text-muted hover:text-fg'}"
        onclick={() => w.focusEntry(m.mode)}
      >
        {#if m.mode !== 'update'}<span aria-hidden="true">{KIND_STYLE[m.mode].glyph}</span>{/if}
        {m.label}
        <span class="kbd">{m.key}</span>
      </button>
    {/each}
    {#if w.entryMode === 'task'}
      <button
        type="button"
        class="ml-auto inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium {w.multiTask ? 'bg-accent-soft text-accent' : 'text-muted hover:text-fg'}"
        aria-pressed={w.multiTask}
        title="On: Enter adds the task and stays for the next. Off: Enter opens its details."
        onclick={() => {
          w.toggleMultiTask();
          field?.focus();
        }}
      >
        {w.multiTask ? '✓ ' : ''}Multi-task entry
      </button>
    {/if}
    {#if w.entryMode === 'decision' && target}
      <span class="ml-2 truncate text-xs text-muted">Will tag {target.task_key}; add more tasks in its editor (Shift+Enter)</span>
    {/if}
    {#if w.entryMode === 'update'}
      <span class="ml-2 truncate text-xs text-muted">
        {target ? `→ ${target.task_key} ${target.title} (${target.percent_complete}%)` : 'Select a task first'}
      </span>
    {/if}
  </div>
  <div class="flex items-end gap-2">
    <textarea
      bind:this={field}
      bind:value={text}
      rows="1"
      class="input resize-none"
      {placeholder}
      aria-label="{current.label} entry"
      disabled={w.entryMode === 'update' && !target}
      {onkeydown}
    ></textarea>
    {#if w.entryMode === 'update'}
      <label class="flex shrink-0 items-center gap-1.5 text-xs text-muted">
        <input
          class="input w-20 text-right tabular-nums"
          inputmode="numeric"
          placeholder={target ? String(target.percent_complete) : ''}
          aria-label="Percent complete"
          bind:value={percent}
          disabled={!target}
          {onkeydown}
        />%
      </label>
    {/if}
    <button class="btn btn-primary shrink-0 py-2" disabled={busy || (w.entryMode === 'update' && !target)} onclick={() => submit(false)}>Add</button>
  </div>
</div>
