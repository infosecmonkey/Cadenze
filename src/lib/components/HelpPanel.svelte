<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { api } from '../api';
  import { renderManual, slug, type HelpPlace } from '../help';
  import { help } from '../help.svelte';
  import { palette } from '../palette.svelte';
  import { snippetParts } from '../search';
  import { nav, toast } from '../state.svelte';
  import { routeKey } from '../tree';
  import { errorMessage, type HelpHit, type HelpPage } from '../types';
  import Icon from './Icon.svelte';

  let pages = $state<HelpPage[]>([]);
  let html = $state('');
  let loadedPage = $state('');
  let query = $state('');
  let hits = $state<HelpHit[] | null>(null);
  let back = $state<HelpPlace[]>([]);
  let body: HTMLElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let panel: HTMLElement | undefined = $state();

  const groups = $derived(
    pages.reduce<{ group: string; pages: HelpPage[] }[]>((out, p) => {
      const g = out.find((x) => x.group === p.group);
      if (g) g.pages.push(p);
      else out.push({ group: p.group, pages: [p] });
      return out;
    }, []),
  );

  onMount(() => {
    api
      .helpPages()
      .then((p) => (pages = p))
      .catch((e) => toast.error(errorMessage(e)));
  });

  // Moving to another screen moves Help to its page.
  let lastRoute = routeKey(nav.route);
  $effect(() => {
    const k = routeKey(nav.route);
    if (k === lastRoute) return;
    lastRoute = k;
    back = [];
    query = '';
    void tick().then(() => help.show());
  });

  // Load and scroll whenever Help is shown somewhere.
  $effect(() => {
    void help.shown;
    const place = help.place;
    void showPlace(place);
  });

  async function showPlace(place: HelpPlace) {
    try {
      if (loadedPage !== place.page) {
        html = renderManual(await api.helpPage(place.page));
        loadedPage = place.page;
      }
      await tick();
      const target = place.heading ? findHeading(place.heading) : null;
      if (target) {
        // Scroll only the panel (scrollIntoView would move the window too).
        if (body) body.scrollTop += target.getBoundingClientRect().top - body.getBoundingClientRect().top - 12;
        target.classList.add('help-flash');
        setTimeout(() => target.classList.remove('help-flash'), 1600);
      } else {
        body?.scrollTo({ top: 0 });
      }
      if (!panel?.contains(document.activeElement)) input?.focus();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  /** A heading by its text, or by its web anchor (from a link). */
  function findHeading(h: string): HTMLElement | null {
    const all = [...(body?.querySelectorAll<HTMLElement>('[data-heading]') ?? [])];
    return all.find((el) => el.dataset.heading === h) ?? all.find((el) => slug(el.dataset.heading ?? '') === h) ?? null;
  }

  function go(place: HelpPlace) {
    back = [...back, help.place].slice(-20);
    query = '';
    hits = null;
    help.show(place);
  }

  function goBack() {
    const prev = back.at(-1);
    if (!prev) return;
    back = back.slice(0, -1);
    help.show(prev);
  }

  function onBodyClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest('a');
    if (!a) return;
    e.preventDefault();
    if (a.dataset.external) {
      void api.openLink(a.dataset.external).catch((err) => toast.error(errorMessage(err)));
    } else if (a.dataset.page !== undefined) {
      go({ page: a.dataset.page || help.place.page, heading: a.dataset.anchor || null });
    }
  }

  // Search the manual as you type.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  $effect(() => {
    const q = query.trim();
    clearTimeout(timer);
    if (!q) {
      hits = null;
      return;
    }
    timer = setTimeout(async () => {
      const mine = ++seq;
      try {
        const r = await api.search(q, { kind: 'all' }, ['help']);
        if (mine === seq) hits = r.help;
      } catch (e) {
        if (mine === seq) toast.error(errorMessage(e));
      }
    }, 150);
    return () => clearTimeout(timer);
  });

  function onKey(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (query) query = '';
    else help.open = false;
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      panel?.querySelector<HTMLElement>('[data-help-hit]')?.focus();
    } else if (e.key === 'Enter' && hits?.[0]) {
      e.preventDefault();
      go({ page: hits[0].page, heading: hits[0].heading });
    }
  }

  function onHitsKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const all = [...(panel?.querySelectorAll<HTMLElement>('[data-help-hit]') ?? [])];
    const i = all.indexOf(document.activeElement as HTMLElement) + (e.key === 'ArrowDown' ? 1 : -1);
    if (i < 0) input?.focus();
    else all[Math.min(i, all.length - 1)]?.focus();
  }
</script>

<!-- Esc inside the panel clears the search, then closes it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  bind:this={panel}
  class="flex w-[23rem] shrink-0 flex-col border-l border-line bg-surface"
  aria-label="Help"
  data-testid="help-panel"
  onkeydown={onKey}
>
  <div class="flex items-center gap-2 border-b border-line px-4 py-3">
    <Icon name="help" size={16} />
    <h2 class="flex-1 text-sm font-semibold">Help</h2>
    <button class="btn btn-ghost py-1 text-xs" onclick={() => (palette.helpOpen = true)} title="Keyboard shortcuts (?)">Shortcuts</button>
    <button class="btn btn-ghost btn-icon" aria-label="Close help" title="Close (Esc)" onclick={() => (help.open = false)}><Icon name="x" /></button>
  </div>

  <div class="space-y-2 border-b border-line px-4 py-3">
    <input
      bind:this={input}
      bind:value={query}
      class="input w-full"
      type="search"
      placeholder="Search the manual…"
      aria-label="Search the manual"
      autocomplete="off"
      spellcheck="false"
      onkeydown={onSearchKey}
    />
    <div class="flex items-center gap-1.5">
      {#if back.length}
        <button class="btn btn-ghost py-1 text-xs" onclick={goBack} aria-label="Back">← Back</button>
      {/if}
      <label class="sr-only" for="help-page">Manual page</label>
      <select id="help-page" class="input min-w-0 flex-1 py-1 text-xs" value={help.place.page} onchange={(e) => go({ page: e.currentTarget.value })}>
        {#each groups as g (g.group)}
          <optgroup label={g.group}>
            {#each g.pages as p (p.stem)}<option value={p.stem}>{p.title}</option>{/each}
          </optgroup>
        {/each}
      </select>
      <button class="btn btn-ghost py-1 text-xs" onclick={() => go(help.here())} title="The page for what's on screen">This screen</button>
    </div>
  </div>

  {#if hits}
    <div class="min-h-0 flex-1 overflow-y-auto px-4 py-3 text-sm" onkeydown={onHitsKey} role="presentation">
      {#if !hits.length}
        <p class="text-muted" role="status">Nothing in the manual matches.</p>
      {/if}
      <ul class="space-y-1" aria-label="Manual results">
        {#each hits as h (h.page + h.heading)}
          <li>
            <button
              data-help-hit
              class="w-full rounded-lg border border-line px-2.5 py-1.5 text-left hover:bg-surface-2 focus:bg-surface-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              onclick={() => go({ page: h.page, heading: h.heading })}
            >
              <span class="mb-0.5 block text-xs text-muted"><span class="font-medium text-fg">{h.heading}</span> · {h.page_title}</span>
              <span class="line-clamp-3">
                {#each snippetParts(h.snippet) as p, i (i)}{#if p.mark}<mark class="rounded bg-accent-soft px-0.5 text-fg">{p.text}</mark>{:else}{p.text}{/if}{/each}
              </span>
            </button>
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <!-- The manual is built into the app (docs/manual); links are handled here. -->
    <article bind:this={body} class="help-body min-h-0 flex-1 overflow-y-auto px-5 py-4 text-sm" onclick={onBodyClick} role="presentation">
      <!-- eslint-disable-next-line svelte/no-at-html-tags -->
      {@html html}
    </article>
  {/if}
</aside>

<style>
  .help-body :global(h1) {
    font-size: 1.25rem;
    font-weight: 600;
    margin-bottom: 0.5rem;
  }
  .help-body :global(h2) {
    font-size: 1rem;
    font-weight: 600;
    margin: 1.5rem 0 0.5rem;
    scroll-margin-top: 0.75rem;
  }
  .help-body :global(h3) {
    font-weight: 600;
    margin: 1.1rem 0 0.4rem;
    scroll-margin-top: 0.75rem;
  }
  .help-body :global(p),
  .help-body :global(ul),
  .help-body :global(ol),
  .help-body :global(table),
  .help-body :global(pre),
  .help-body :global(blockquote) {
    margin-bottom: 0.75rem;
    line-height: 1.55;
  }
  .help-body :global(ul) {
    list-style: disc;
    padding-left: 1.25rem;
  }
  .help-body :global(ol) {
    list-style: decimal;
    padding-left: 1.25rem;
  }
  .help-body :global(li) {
    margin-bottom: 0.2rem;
  }
  .help-body :global(blockquote) {
    color: var(--color-muted);
  }
  .help-body :global(a) {
    color: var(--color-accent);
  }
  .help-body :global(a:hover) {
    text-decoration: underline;
  }
  .help-body :global(code) {
    font-size: 0.85em;
    border-radius: 0.25rem;
    padding: 0.05rem 0.3rem;
    background: var(--color-surface-2);
  }
  .help-body :global(pre) {
    overflow-x: auto;
    border-radius: 0.5rem;
    padding: 0.6rem 0.75rem;
    background: var(--color-surface-2);
  }
  .help-body :global(pre code) {
    padding: 0;
  }
  .help-body :global(table) {
    display: block;
    overflow-x: auto;
    font-size: 0.8rem;
    border-collapse: collapse;
  }
  .help-body :global(th),
  .help-body :global(td) {
    border: 1px solid var(--color-line);
    padding: 0.3rem 0.5rem;
    text-align: left;
    vertical-align: top;
  }
  .help-body :global(.help-flash) {
    border-radius: 0.25rem;
    background: var(--color-accent-soft);
    transition: background 1.2s;
  }
</style>
