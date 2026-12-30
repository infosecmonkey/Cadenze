<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { nav } from '../state.svelte';
  import { syncWatch } from '../sync.svelte';
  import { help } from '../help.svelte';
  import { MOD } from '../keys';
  import { treeKeyAction, treeKeyFor, visibleNodes, type VisibleNode } from '../tree';
  import logoDark from '../../assets/brand/logo-dark.svg';
  import logoLight from '../../assets/brand/logo-light.svg';
  import Icon from './Icon.svelte';

  onMount(() => syncWatch.start());
  // Ticks so "Synced 2 min ago" stays current.
  let clock = $state(Date.now());
  onMount(() => {
    const t = setInterval(() => (clock = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  function ago(iso: string): string {
    const mins = Math.floor((clock - new Date(iso).getTime()) / 60_000);
    if (mins < 1) return 'just now';
    if (mins < 60) return `${mins} min ago`;
    const h = Math.floor(mins / 60);
    return h < 24 ? `${h} h ago` : new Date(iso).toLocaleDateString();
  }

  interface Props {
    onnewcustomer: () => void;
  }
  let { onnewcustomer }: Props = $props();

  let treeEl: HTMLElement | undefined = $state();
  let focusedKey = $state('');

  const rows = $derived(visibleNodes(nav.tree, nav.expanded));
  const selectedKey = $derived(treeKeyFor(nav.route));
  // Roving tabindex: exactly one row is tabbable.
  const tabKey = $derived(
    rows.some((r) => r.node.key === focusedKey)
      ? focusedKey
      : rows.some((r) => r.node.key === selectedKey)
        ? selectedKey
        : (rows[0]?.node.key ?? ''),
  );

  async function focusRow(key: string) {
    focusedKey = key;
    await tick();
    treeEl?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)?.focus();
  }

  function activate(row: VisibleNode) {
    focusedKey = row.node.key;
    if (row.node.group) return nav.setExpanded(row.node.key, !nav.expanded.has(row.node.key));
    nav.go(row.node.route);
    if (row.node.children.length) nav.setExpanded(row.node.key, true);
  }

  function onkeydown(e: KeyboardEvent, row: VisibleNode) {
    const action = treeKeyAction(rows, row.node.key, e.key, nav.expanded);
    if (!action) return;
    e.preventDefault();
    switch (action.type) {
      case 'focus':
        void focusRow(action.key);
        break;
      case 'expand':
        nav.setExpanded(action.key, true);
        break;
      case 'collapse':
        nav.setExpanded(action.key, false);
        break;
      case 'activate':
        activate(row);
        break;
    }
  }
</script>

<aside class="flex h-full w-72 shrink-0 flex-col border-r border-line bg-sidebar">
  <div class="px-5 pt-5 pb-4">
    <!-- The wordmark has navy lettering; the white version is for the dark theme. -->
    <img src={logoLight} alt="Cadenze" class="h-11 w-auto dark:hidden" />
    <img src={logoDark} alt="Cadenze" class="hidden h-11 w-auto dark:block" />
  </div>

  <div class="flex items-center justify-between px-5 pt-2 pb-1.5">
    <span class="text-[11px] font-semibold tracking-wider text-subtle uppercase">Customers</span>
    <button class="btn btn-ghost btn-icon -mr-1.5 py-1" aria-label="New customer" title="New customer" onclick={onnewcustomer}>
      <Icon name="plus" size={15} />
    </button>
  </div>

  <div class="flex-1 overflow-y-auto px-2.5 pb-4">
    {#if nav.loaded && rows.length === 0}
      <p class="px-3 py-6 text-sm text-muted">
        No customers yet. Press <span class="font-medium text-fg">+</span> to add your first one.
      </p>
    {/if}
    <div bind:this={treeEl} role="tree" aria-label="Customers" class="space-y-px">
      {#each rows as row (row.node.key)}
        {@const n = row.node}
        {@const open = nav.expanded.has(n.key)}
        {@const selected = n.key === selectedKey}
        <div
          role="treeitem"
          aria-level={row.depth + 1}
          aria-expanded={n.children.length ? open : undefined}
          aria-selected={selected}
          tabindex={n.key === tabKey ? 0 : -1}
          data-key={n.key}
          class="group flex cursor-default items-center gap-1.5 rounded-lg py-1.5 pr-2.5 text-[13px] transition-colors outline-none
            focus-visible:ring-2 focus-visible:ring-ring
            {selected ? 'bg-surface font-medium text-fg shadow-xs' : 'text-muted hover:bg-surface/60 hover:text-fg'}"
          style="padding-left: {0.5 + row.depth * 0.9}rem"
          onclick={() => activate(row)}
          onkeydown={(e) => onkeydown(e, row)}
          onfocus={() => (focusedKey = n.key)}
        >
          {#if n.children.length}
            <button
              tabindex="-1"
              aria-label={open ? 'Collapse' : 'Expand'}
              class="-my-1 rounded p-0.5 text-subtle hover:text-fg"
              onclick={(e) => {
                e.stopPropagation();
                nav.setExpanded(n.key, !open);
              }}
            >
              <Icon name="chevron" size={13} class="transition-transform duration-150 {open ? 'rotate-90' : ''}" />
            </button>
          {:else}
            <span class="w-[17px]"></span>
          {/if}
          <Icon name={n.icon} size={15} class={selected && !n.color ? 'text-accent' : ''} style={n.color ? `color: ${n.color}` : undefined} />
          <span class="min-w-0 flex-1 truncate">{n.label}</span>
          {#if n.meta}
            <span class="text-[11px] text-subtle tabular-nums">{n.meta}</span>
          {/if}
        </div>
      {/each}
    </div>
  </div>

  <div class="border-t border-line px-2.5 pt-2">
    {#if syncWatch.status?.enabled}
      {@const st = syncWatch.status}
      {@const trouble = !!st.last_error || st.held > 0 || !!st.last_report?.needs_update}
      <button
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1 text-[12px] {trouble ? 'text-amber-700 dark:text-amber-400' : 'text-subtle hover:text-fg'}"
        onclick={() => nav.go({ kind: 'settings' })}
        title={st.offline ? "Can't reach your sync server. Changes are kept here and go out when it's back." : (st.last_error ?? 'Sync with your other Macs. Open Settings → Sync')}
        data-testid="sync-indicator"
      >
        <Icon name="sync" size={13} class={st.running ? 'animate-spin [animation-duration:2s]' : ''} />
        <span class="truncate">
          {#if st.running}Syncing…
          {:else if st.offline}Offline · changes wait
          {:else if st.last_error}Sync problem
          {:else if st.last_report?.needs_update}Update Cadenze to sync
          {:else if st.held > 0}{st.held} waiting to sync
          {:else if st.last_sync_at}Synced {ago(st.last_sync_at)}
          {:else}Not synced yet{/if}
        </span>
      </button>
    {/if}
    <button
      class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-[13px] {nav.route.kind === 'settings' ? 'bg-surface font-medium text-fg' : 'text-muted hover:bg-surface/60 hover:text-fg'}"
      onclick={() => nav.go({ kind: 'settings' })}
    >
      <Icon name="gear" size={15} /> Settings
    </button>
    <button
      class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-[13px] {help.open ? 'bg-surface font-medium text-fg' : 'text-muted hover:bg-surface/60 hover:text-fg'}"
      onclick={() => help.toggle()}
      aria-pressed={help.open}
      title="The manual, open at this screen ({MOD}?)"
    >
      <Icon name="help" size={15} /> Help
    </button>
  </div>
  <div class="px-5 py-3 text-[11px] text-subtle">
    <span class="kbd">↑</span><span class="kbd">↓</span> move · <span class="kbd">→</span><span class="kbd">←</span> open/close
    · <span class="kbd">↵</span> go
  </div>
</aside>
