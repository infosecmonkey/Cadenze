<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { api } from '../api';
  import Icon from '../components/Icon.svelte';
  import Modal from '../components/Modal.svelte';
  import { formatDate } from '../format';
  import { help } from '../help.svelte';
  import { FILTERS, KIND_LABEL, answerParts, clock, firstMark, groupHits, isTaskCount, snippetParts } from '../search';
  import { nav, toast } from '../state.svelte';
  import {
    errorMessage,
    PROVIDERS,
    providerLabel,
    type AskAnswer,
    type AskSource,
    type AskTurn,
    type HelpHit,
    type Provider,
    type SearchHit,
    type SearchResults,
    type SearchScopeKind,
    type Settings,
  } from '../types';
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

  // ---- Asking a model ----

  type Model = Provider | 'search';
  const MODEL_KEY = 'cadenze.chat.model';
  const MODEL_FIELD = { Anthropic: 'anthropic_model', OpenAI: 'openai_model', Gemini: 'gemini_model', AzureOpenAI: 'azure_deployment', Ollama: 'ollama_model', OllamaRemote: 'ollama_remote_model' } as const;
  let settings = $state<Settings | null>(null);
  let keys = $state<Record<Provider, boolean> | null>(null);
  /** Ollama with no saved model uses the first one installed, if any. */
  let installed = $state<Partial<Record<Provider, boolean>>>({});
  let model = $state<Model>('search');

  interface Exchange {
    question: string;
    answer: AskAnswer | null;
    error: string | null;
  }
  let turns = $state<Exchange[]>([]);
  let asking = $state(false);
  let askSeq = 0;
  let previewOpen = $state(false);
  let preview = $state<{ prompt: string; terms: string[]; question: string } | null>(null);

  const chosen = $derived(model === 'search' ? null : PROVIDERS.find((p) => p.value === model)!);
  const modelLabel = $derived(model === 'search' ? '' : providerLabel(model, settings?.ai));

  function usable(p: Provider): boolean {
    if (!settings) return false;
    const ai = settings.ai;
    if (p === 'Ollama') return !!ai.ollama_model.trim() || !!installed.Ollama;
    if (p === 'OllamaRemote') return !!ai.ollama_remote_url.trim() && (!!ai.ollama_remote_model.trim() || !!installed.OllamaRemote);
    if (p === 'AzureOpenAI' && !ai.azure_endpoint.trim()) return false;
    return !!keys?.[p] && !!ai[MODEL_FIELD[p]].trim();
  }

  onMount(() => {
    input?.focus();
    void (async () => {
      try {
        [settings, keys] = await Promise.all([api.getSettings(), api.aiKeyStatus()]);
        const ai = settings.ai;
        const check = async (p: Provider, url: string, saved: string) => {
          if (saved.trim() || !url.trim()) return;
          installed[p] = await api
            .ollamaModels(url)
            .then((l) => l.length > 0)
            .catch(() => false);
        };
        await Promise.all([check('Ollama', ai.ollama_url, ai.ollama_model), check('OllamaRemote', ai.ollama_remote_url, ai.ollama_remote_model)]);
        // Only a local or private model is remembered; a cloud one is picked each time.
        const saved = localStorage.getItem(MODEL_KEY) as Model | null;
        if (saved === 'search' || ((saved === 'Ollama' || saved === 'OllamaRemote') && usable(saved))) model = saved;
        else if (!saved && usable('Ollama')) model = 'Ollama';
      } catch (e) {
        toast.error(errorMessage(e));
      }
    })();
  });

  function pickModel(m: Model) {
    model = m;
    try {
      if (m === 'search' || m === 'Ollama' || m === 'OllamaRemote') localStorage.setItem(MODEL_KEY, m);
    } catch {
      // No storage: the choice lasts while the panel is open.
    }
  }

  const history = (): AskTurn[] =>
    turns.filter((t) => t.answer).map((t) => ({ question: t.question, answer: t.answer!.text }));

  async function ask(question: string, terms: string[] | null = null) {
    if (model === 'search' || asking) return;
    const provider = model;
    const mine = ++askSeq;
    const prior = history();
    turns.push({ question, answer: null, error: null });
    const turn = turns[turns.length - 1]!;
    asking = true;
    try {
      const a = await api.ask(question, { kind: scope, id: scopeId }, provider, prior, terms);
      if (mine === askSeq) turn.answer = a;
    } catch (e) {
      if (mine === askSeq) turn.error = errorMessage(e);
    } finally {
      if (mine === askSeq) asking = false;
    }
    await tick();
    input?.select();
  }

  function stopAsking() {
    askSeq++;
    asking = false;
    const last = turns.at(-1);
    if (last && !last.answer && !last.error) last.error = 'Stopped.';
  }

  async function showPreview() {
    const q = query.trim();
    if (!q || model === 'search') return;
    try {
      const p = await api.askPreview(q, { kind: scope, id: scopeId }, model, history());
      preview = { prompt: p.prompt, terms: p.terms, question: q };
      previewOpen = true;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  function openSource(s: AskSource) {
    if (s.hit) open(s.hit);
    else if (s.help) openHelp(s.help);
  }

  function openHelp(h: HelpHit) {
    help.show({ page: h.page, heading: h.heading });
  }

  const sourceLabel = (s: AskSource) =>
    s.help
      ? `Manual · ${s.help.heading}`
      : s.hit
        ? `${KIND_LABEL[s.hit.kind]}${where(s.hit) ? ` ${where(s.hit)}` : ''}${s.hit.meeting_at ? ` · ${formatDate(s.hit.meeting_at)}` : ''}`
        : '';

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
      const q = query.trim();
      void run();
      if (q && model !== 'search') await ask(q);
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
    {#if turns.length}
      <button class="btn btn-ghost py-1 text-xs" onclick={() => ((turns = []), stopAsking(), input?.focus())}>New conversation</button>
    {/if}
    <button class="btn btn-ghost btn-icon" aria-label="Close chat" title="Close (Esc)" onclick={onclose}><Icon name="x" /></button>
  </div>

  <div class="space-y-2 border-b border-line px-4 py-3">
    <input
      bind:this={input}
      bind:value={query}
      class="input w-full"
      type="search"
      placeholder={model === 'search' ? 'Search tasks, notes, decisions, transcripts…' : 'Ask a question, or search…'}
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
    <div class="flex items-center gap-1.5 text-xs">
      <label class="text-muted" for="chat-model">Answer with</label>
      <select id="chat-model" class="input w-auto py-1 text-xs" value={model} onchange={(e) => pickModel(e.currentTarget.value as Model)}>
        <option value="search">Search only</option>
        {#each PROVIDERS as p (p.value)}
          <option value={p.value} disabled={!usable(p.value)}>{providerLabel(p.value, settings?.ai)}{usable(p.value) ? '' : ' (not set up)'}</option>
        {/each}
      </select>
      {#if chosen && query.trim()}
        <button class="ml-auto text-accent hover:underline" onclick={showPreview}>See what will be sent</button>
      {/if}
    </div>
    {#if chosen}
      <p class="text-xs text-subtle" data-testid="ask-where">
        {#if chosen.cloud}
          Enter sends your question and the passages found to {chosen.company}.
        {:else if model === 'OllamaRemote'}
          Enter asks {modelLabel}, over your private network.
        {:else}
          Enter asks Ollama on this Mac; nothing leaves your computer.
        {/if}
      </p>
    {/if}
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto px-4 py-3 text-sm" bind:this={list} onkeydown={onListKey} role="presentation">
    {#if turns.length}
      <ol class="mb-4 space-y-3" aria-label="Conversation">
        {#each turns as t, ti (ti)}
          <li class="rounded-xl border border-line bg-surface-2/50 p-3" data-testid="chat-turn">
            <p class="mb-1.5 font-medium">{t.question}</p>
            {#if t.error}
              <p class="text-danger" role="alert">{t.error}</p>
            {:else if !t.answer}
              <p class="flex items-center gap-2 text-muted" role="status">
                Thinking…
                <button class="text-accent hover:underline" onclick={stopAsking}>Stop</button>
              </p>
            {:else}
              {@const a = t.answer}
              <p class="whitespace-pre-line {a.not_found ? 'text-muted' : ''}" data-testid="chat-answer">
                {#each answerParts(a.text) as part, i (i)}
                  {#if part.cite}
                    {@const src = a.sources.find((x) => x.n === part.cite)}
                    <button
                      data-hit
                      class="mx-px rounded bg-accent-soft px-1 align-baseline text-[11px] font-medium text-fg hover:underline"
                      title={src ? sourceLabel(src) : ''}
                      aria-label="Source {part.cite}"
                      onclick={() => src && openSource(src)}>{part.cite}</button
                    >
                  {:else}{part.text}{/if}
                {/each}
              </p>
              {#if a.cited.length}
                <ul class="mt-2 space-y-0.5 text-xs text-muted" aria-label="Sources">
                  {#each a.cited as n (n)}
                    {@const src = a.sources.find((x) => x.n === n)}
                    {#if src}
                      <li>
                        <button data-hit class="text-left hover:text-fg hover:underline" onclick={() => openSource(src)}>
                          <span class="font-medium text-fg">{n}</span>
                          {sourceLabel(src)}
                        </button>
                      </li>
                    {/if}
                  {/each}
                </ul>
              {/if}
              <p class="mt-1.5 text-[11px] text-subtle">
                {a.model} · read {a.sources.length} passage{a.sources.length === 1 ? '' : 's'}{#if a.not_found}&nbsp;· the search results below may still help{/if}
              </p>
              {#if isTaskCount(t.question)}
                <p class="mt-1.5 text-xs text-muted">
                  For counts of tasks, the
                  <button class="text-accent hover:underline" onclick={() => nav.go({ kind: 'dashboard', seriesId: ws.series.id })}>series dashboard</button>
                  is exact.
                </p>
              {/if}
            {/if}
          </li>
        {/each}
      </ol>
    {/if}
    {#if !query.trim()}
      <p class="text-muted">
        Search this meeting and earlier ones: tasks and their updates, notes, decisions, AI summaries and transcripts. Words match their start, so
        <span class="font-medium">device</span> finds <span class="font-medium">devices</span>.
      </p>
    {:else if results}
      {#if turns.length}<h3 class="mb-2 text-xs font-semibold tracking-wider text-subtle uppercase">Search results</h3>{/if}
      {#if results.loose}
        <p class="mb-3 text-xs text-muted" role="status">No passage has all of those words. These have some of them.</p>
      {/if}
      {#if !results.hits.length && !results.help.length}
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
      {#if results.help.length}
        <div class="mt-4">
          <div class="mb-1 text-xs font-medium text-subtle">From the manual</div>
          <ul class="space-y-1" aria-label="From the manual">
            {#each results.help as h (h.page + h.heading)}
              <li>
                <button
                  data-hit
                  class="w-full rounded-lg border border-dashed border-line px-2.5 py-1.5 text-left hover:bg-surface-2 focus:bg-surface-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  onclick={() => openHelp(h)}
                >
                  <span class="mb-0.5 flex items-center gap-1.5 text-xs text-muted">
                    <Icon name="help" size={12} /><span class="font-medium text-fg">{h.heading}</span><span class="truncate">· {h.page_title}</span>
                  </span>
                  <span class="line-clamp-2">
                    {#each snippetParts(h.snippet) as p, i (i)}{#if p.mark}<mark class="rounded bg-accent-soft px-0.5 text-fg">{p.text}</mark>{:else}{p.text}{/if}{/each}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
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

{#if preview}
  <Modal
    bind:open={previewOpen}
    title="What will be sent to {modelLabel}"
    description={chosen?.cloud ? `Exactly this text goes to ${chosen.company} when you ask.` : `Exactly this text goes to ${modelLabel} when you ask.`}
    submitLabel="Ask {modelLabel}"
    wide
    onsubmit={() => {
      const p = preview!;
      previewOpen = false;
      void ask(p.question, p.terms);
    }}
  >
    <pre class="max-h-[50vh] overflow-auto rounded-xl bg-surface-2 p-3 text-xs whitespace-pre-wrap" aria-label="Prompt">{preview.prompt}</pre>
  </Modal>
{/if}
