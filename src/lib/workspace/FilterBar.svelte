<script lang="ts">
  import { defaultFilters, isDefaultFilters, type ItemKind } from '../feed';
  import { TASK_STATUSES, type TaskStatus } from '../types';
  import { KIND_STYLE, STATUS_STYLE } from '../components/TaskBadge.svelte';
  import type { WorkspaceState } from './state.svelte';

  let { w }: { w: WorkspaceState } = $props();

  const f = $derived(w.filters);
  const kinds: ItemKind[] = ['task', 'note', 'decision'];
  const counts = $derived({
    task: w.items.filter((i) => i.kind === 'task').length,
    note: w.items.filter((i) => i.kind === 'note').length,
    decision: w.items.filter((i) => i.kind === 'decision').length,
  });

  // Shared contacts (you, your account manager) always, so "my tasks" is one
  // pick away; then anyone else who owns a task in the feed, by name or
  // through a team.
  const shared = $derived(w.liveContacts.filter((c) => c.customer_id === null).map((c) => c.id));
  const owners = $derived(
    [
      ...new Set(
        w.ws!.tasks.flatMap((t) => [
          ...t.assignees.map((a) => a.contact_id),
          ...(w.ws!.teams ?? []).filter((x) => t.teams?.includes(x.id)).flatMap((x) => x.members),
        ]),
      ),
    ]
      .filter((id) => !shared.includes(id))
      .sort((a, b) => w.contactName(a).localeCompare(w.contactName(b))),
  );

  function toggleKind(k: ItemKind) {
    w.setFilters({ ...f, kinds: { ...f.kinds, [k]: !f.kinds[k] } });
  }

  function toggleStatus(s: TaskStatus) {
    const statuses = f.statuses.includes(s) ? f.statuses.filter((x) => x !== s) : [...f.statuses, s];
    w.setFilters({ ...f, statuses });
  }

  const chip = (on: boolean) =>
    `inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors ${
      on ? 'border-accent/40 bg-accent-soft text-fg' : 'border-line text-muted hover:bg-surface-2'
    }`;
</script>

<div class="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-line px-8 py-2.5" role="toolbar" aria-label="Feed filters">
  <div class="flex items-center gap-1.5" role="group" aria-label="Item types">
    {#each kinds as k (k)}
      <button class={chip(f.kinds[k])} aria-pressed={f.kinds[k]} onclick={() => toggleKind(k)}>
        <span aria-hidden="true">{KIND_STYLE[k].glyph}</span>{KIND_STYLE[k].label}s
        <span class="text-subtle tabular-nums">{counts[k]}</span>
      </button>
    {/each}
  </div>
  <span class="h-4 w-px bg-line" aria-hidden="true"></span>
  <div class="flex items-center gap-1.5" role="group" aria-label="Task status">
    {#each TASK_STATUSES as s (s.value)}
      <button class={chip(f.statuses.includes(s.value))} aria-pressed={f.statuses.includes(s.value)} onclick={() => toggleStatus(s.value)}>
        <span aria-hidden="true">{STATUS_STYLE[s.value].glyph}</span>{s.label}
      </button>
    {/each}
  </div>
  <label class="flex items-center gap-2 text-xs text-muted">
    Show tasks for
    <select class="input w-44 py-1 text-xs" value={f.assignee} onchange={(e) => w.setFilters({ ...f, assignee: e.currentTarget.value })}>
      <option value="any">Anyone</option>
      <option value="none">Unassigned</option>
      {#if shared.length}
        <optgroup label="Shared with all customers">
          {#each shared as id (id)}<option value={id}>{w.contactName(id)}</option>{/each}
        </optgroup>
      {/if}
      {#if w.ws?.teams.length}
        <optgroup label="Teams">
          {#each w.ws.teams as t (t.id)}<option value="team:{t.id}">{t.name}</option>{/each}
        </optgroup>
      {/if}
      {#if owners.length}
        <optgroup label="Others with tasks here">
          {#each owners as id (id)}<option value={id}>{w.contactName(id)}</option>{/each}
        </optgroup>
      {/if}
    </select>
  </label>
  <button
    class="ml-auto inline-flex items-center gap-1.5 rounded-lg px-2 py-0.5 text-xs {w.multiCard ? 'text-muted hover:text-fg' : 'bg-surface-2 text-fg'}"
    aria-pressed={!w.multiCard}
    title="Single card: opening one card folds the others, to save screen space"
    onclick={() => w.toggleMultiCard()}
  >
    {w.multiCard ? 'Multi card' : 'Single card'}
  </button>
  <button class="inline-flex items-center gap-1.5 text-xs text-muted hover:text-fg" onclick={() => w.toggleAllExpanded()} title="Shift+E">
    {w.allExpanded ? 'Collapse all' : 'Expand all'} <span class="kbd">⇧E</span>
  </button>
  {#if !isDefaultFilters(f)}
    <button class="text-xs text-accent hover:underline" onclick={() => w.setFilters(defaultFilters())}>Clear filters</button>
  {/if}
</div>
