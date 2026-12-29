<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { api } from '../api';
  import Icon from '../components/Icon.svelte';
  import { formatDate } from '../format';
  import { FILTERS, KIND_LABEL, clock, firstMark, groupHits, snippetParts } from '../search';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, type SearchHit, type SearchResults, type SearchScopeKind } from '../types';
  import type { WorkspaceState } from './state.svelte';

  interface Props {
    w: WorkspaceState;
    onclose: () => void;
  }
  let { w, onclose }: Props = $props();

  const ws = $derived(w.ws!);
  // A one-off meeting's series is just this meeting, so look across the customer.
  // svelte-ignore state_referenced_locally
  let scope = $state<SearchScopeKind>(w.ws!.series.one_off ? 'customer' : 'series');
  let query = $state('');
  let filters = $state<string[]>([]);
  let results = $state<SearchResults | null>(null);
  let busy = $state(false);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLElement | undefined = $state();

  const scopes = $derived<{ id: SearchScopeKind; label: string }[]>([
    { id: 'meeting', label: 'This meeting' },
    ...(ws.series.one_off ? [] : [{ id: 'series' as const, label: 'This series' }]),
    { id: 'customer', label: ws.customer.name },
    { id: 'all', label: 'All customers' },
  ]);
  const scopeId = $derived(
    scope === 'meeting' ? ws.meeting.id : scope === 'series' ? ws.series.id : scope === 'customer' ? ws.customer.id : null,
  );
  const groups = $derived(results ? groupHits(results.hits) : []);
  const wider = $derived(scopes[scopes.findIndex((s) => s.id === scope) + 1] ?? null);

  onMount(() => input?.focus());

  // Search as you type, a moment after the last key.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  $effect(() => {
    void [query, scope, filters];
    clearTimeout(timer);
    timer = setTimeout(run, 200);
    return () => clearTimeout(timer);
  });

  async function run() {
    const q = query.trim();
    if (!q) {
      results = null;
      return;
    }
    const mine = ++seq;
    busy = true;
    try {
      const kinds = FILTERS.filter((f) => filters.includes(f.id)).flatMap((f) => f.kinds);
      const r = await api.search(q, { kind: scope, id: scopeId }, kinds);
      if (mine === seq) results = r;
    } catch (e) {
      if (mine === seq) toast.error(errorMessage(e));
    } finally {
      if (mine === seq) busy = false;
    }
  }

  function toggle(id: string) {
    filters = filters.includes(id) ? filters.filter((f) => f !== id) : [...filters, id];
  }

  function open(h: SearchHit) {
    if (h.kind === 'task' || h.kind === 'step' || h.kind === 'update') {
      if (h.task_key) void w.openTaskKey(h.task_key);
      return;
    }
    if (!h.meeting_id) return;
    if (h.kind === 'transcript' || h.kind === 'summary') {
      if (h.kind === 'transcript') nav.pendingTranscript = { at: h.at_s, term: firstMark(h.snippet) };
      nav.go({ kind: 'report', meetingId: h.meeting_id });
      return;
    }
    const key = `${h.kind}:${h.row_id}`;
    if (h.meeting_id === ws.meeting.id) {
      w.selectedKey = key;
      w.setExpanded(key, true);
    } else {
      nav.pendingItem = key;
      nav.go({ kind: 'meeting', meetingId: h.meeting_id });
    }
  }

  function hitButtons(): HTMLElement[] {
    return [...(list?.querySelectorAll<HTMLElement>('[data-hit]') ?? [])];
  }

  async function onInputKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      clearTimeout(timer);
      await run();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      await tick();
      hitButtons()[0]?.focus();
    }
  }

  function onListKey(e: KeyboardEvent) {
    const all = hitButtons();
    const i = all.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const next = i + (e.key === 'ArrowDown' ? 1 : -1);
      if (next < 0) input?.focus();
      else all[Math.min(next, all.length - 1)]?.focus();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      input?.focus();
    }
  }

  const where = (h: SearchHit) =>
    h.kind === 'transcript' && h.at_s !== null ? clock(h.at_s) : h.task_key ? h.task_key : null;
</script>

<aside class="flex w-[26rem] shrink-0 flex-col border-l border-line bg-surface" aria-label="Chat" data-testid="chat-panel">
  <div class="flex items-center gap-2 border-b border-line px-4 py-3">
    <Icon name="search" size={16} />
    <h2 class="flex-1 text-sm font-semibold">Chat</h2>
    <button class="btn btn-ghost btn-icon" aria-label="Close chat" title="Close (Esc)" onclick={onclose}><Icon name="x" /></button>
  </div>

  <div class="space-y-2 border-b border-line px-4 py-3">
    <input
      bind:this={input}
      bind:value={query}
      class="input w-full"
      type="search"
      placeholder="Search tasks, notes, decisions, transcripts…"
      aria-label="Search meetings"
      autocomplete="off"
      spellcheck="false"
      onkeydown={onInputKey}
    />
    <div class="flex flex-wrap items-center gap-1.5">
      <label class="sr-only" for="chat-scope">Where to look</label>
      <select id="chat-scope" class="input w-auto py-1 text-xs" bind:value={scope}>
        {#each scopes as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
      </select>
      {#each FILTERS as f (f.id)}
        <button
          class="rounded-full border px-2 py-0.5 text-xs font-medium transition-colors {filters.includes(f.id)
            ? 'border-accent/40 bg-accent-soft text-fg'
            : 'border-line text-muted hover:bg-surface-2'}"
          aria-pressed={filters.includes(f.id)}
          onclick={() => toggle(f.id)}>{f.label}</button
        >
      {/each}
    </div>
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto px-4 py-3 text-sm" bind:this={list} onkeydown={onListKey} role="presentation">
    {#if !query.trim()}
      <p class="text-muted">
        Search this meeting and earlier ones: tasks and their updates, notes, decisions, AI summaries and transcripts. Words match their start, so
        <span class="font-medium">device</span> finds <span class="font-medium">devices</span>.
      </p>
    {:else if results}
      {#if results.loose}
        <p class="mb-3 text-xs text-muted" role="status">No passage has all of those words. These have some of them.</p>
      {/if}
      {#if !results.hits.length}
        <p class="text-muted" role="status">
          {busy ? 'Searching…' : 'Nothing found.'}
          {#if wider && !busy}
            <button class="ml-1 text-accent hover:underline" onclick={() => (scope = wider.id)}>Look in {wider.id === 'customer' ? `all of ${wider.label}` : wider.label.toLowerCase()}</button>
          {/if}
        </p>
      {/if}
      <ol class="space-y-4" aria-label="Search results">
        {#each groups as g (g.key)}
          <li>
            <div class="mb-1 text-xs font-medium text-subtle">
              {#if g.meetingAt}{formatDate(g.meetingAt)}{#if g.meetingTitle}&nbsp;· {g.meetingTitle}{/if}{:else}Tasks{/if}
              {#if scope === 'customer' || scope === 'all'}
                · {g.oneOff ? 'One-off' : g.seriesName}{#if scope === 'all'}&nbsp;· {g.customerName}{/if}
              {/if}
              {#if g.meetingId === ws.meeting.id}<span class="chip ml-1">This meeting</span>{/if}
            </div>
            <ul class="space-y-1">
              {#each g.hits as h (h.kind + h.row_id + (h.at_s ?? ''))}
                <li>
                  <button
                    data-hit
                    class="w-full rounded-lg border border-line px-2.5 py-1.5 text-left hover:bg-surface-2 focus:bg-surface-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                    onclick={() => open(h)}
                  >
                    <span class="mb-0.5 flex items-center gap-1.5 text-xs text-muted">
                      <span class="font-medium text-fg">{KIND_LABEL[h.kind]}</span>
                      {#if where(h)}<span class="font-mono">{where(h)}</span>{/if}
                      {#if (h.kind === 'update' || h.kind === 'step') && h.task_title}<span class="truncate">· {h.task_title}</span>{/if}
                    </span>
                    <span class="line-clamp-3 whitespace-pre-line">
                      {#each snippetParts(h.snippet) as p, i (i)}{#if p.mark}<mark class="rounded bg-accent-soft px-0.5 text-fg">{p.text}</mark>{:else}{p.text}{/if}{/each}
                    </span>
                  </button>
                </li>
              {/each}
            </ul>
          </li>
        {/each}
      </ol>
      {#if results.untranscribed.length}
        <div class="mt-4 rounded-lg border border-dashed border-line p-2.5 text-xs text-muted" data-testid="untranscribed">
          <p class="mb-1 font-medium">Recorded, not transcribed, so not searched:</p>
          <ul class="space-y-0.5">
            {#each results.untranscribed as u (u.meeting_id)}
              <li>
                <button class="text-accent hover:underline" onclick={() => nav.go({ kind: 'report', meetingId: u.meeting_id })}>
                  {formatDate(u.scheduled_at)}{u.title ? ` · ${u.title}` : ''}
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </div>
</aside>
