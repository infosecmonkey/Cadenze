<script lang="ts">
  import { tick } from 'svelte';
  import { fuzzyFilter } from '../fuzzy';
  import { help } from '../help.svelte';
  import { MOD } from '../keys';
  import { palette, type PaletteCommand } from '../palette.svelte';
  import { api } from '../api';
  import { nav, toast } from '../state.svelte';
  import { errorMessage } from '../types';
  import { pathTo, treeKeyFor, type TreeNode } from '../tree';
  import Icon from './Icon.svelte';

  let { onnewcustomer }: { onnewcustomer: () => void } = $props();

  async function backupNow() {
    try {
      const out = await api.backupNow();
      toast.success(`Backed up to ${out.written.length} folder${out.written.length === 1 ? '' : 's'}` + (out.errors.length ? ` (${out.errors.length} failed)` : ''));
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  let dialog: HTMLDialogElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let query = $state('');
  let active = $state(0);

  // Inside a customer, Go to lists only that customer's places, unless widened.
  const customer = $derived(pathTo(nav.tree, treeKeyFor(nav.route))[0] ?? null);
  let everywhere = $state(false);
  const scoped = $derived(!!customer && !everywhere);

  const goTo = (roots: TreeNode[]) => {
    const out: PaletteCommand[] = [];
    const walk = (nodes: TreeNode[], path: string[]) => {
      for (const n of nodes) {
        const label = [...path, n.label].join(' › ');
        out.push({ id: `go:${n.key}`, group: 'Go to', label, run: () => nav.go(n.route) });
        walk(n.children, [...path, n.label]);
      }
    };
    walk(roots, []);
    return out;
  };
  const navCommands = $derived(goTo(scoped && customer ? [customer] : nav.tree));
  const elsewhere = $derived(scoped ? goTo(nav.tree.filter((c) => c.key !== customer?.key)) : []);

  const commands = $derived<PaletteCommand[]>([
    ...palette.contextual,
    { id: 'new-customer', group: 'Actions', label: 'New customer', run: onnewcustomer },
    { id: 'import-bundle', group: 'Actions', label: 'Import a Cadenze bundle (from a colleague)', run: () => (palette.importOpen = true) },
    { id: 'backup-now', group: 'Actions', label: 'Back up now', run: () => void backupNow() },
    { id: 'help', group: 'Help', label: 'Keyboard shortcuts', hint: '?', run: () => (palette.helpOpen = true) },
    { id: 'manual', group: 'Help', label: 'Help for this screen (the manual)', hint: `${MOD}?`, run: () => help.show() },
    { id: 'home', group: 'Go to', label: 'Home', run: () => nav.go({ kind: 'home' }) },
    { id: 'settings', group: 'Go to', label: 'Settings', run: () => nav.go({ kind: 'settings' }) },
    ...navCommands,
  ]);
  const local = $derived(fuzzyFilter(commands, query, (c) => `${c.label} ${c.group}`));
  // Nothing here matches: offer other customers rather than a dead end.
  const fallback = $derived(
    query.trim() && !local.some((c) => c.group === 'Go to')
      ? fuzzyFilter(elsewhere, query, (c) => c.label).map((c) => ({ ...c, group: 'Elsewhere' }))
      : [],
  );
  const results = $derived([...local, ...fallback].slice(0, 50));

  $effect(() => {
    if (!dialog) return;
    if (palette.open && !dialog.open) {
      query = '';
      active = 0;
      everywhere = false;
      dialog.showModal();
      void tick().then(() => input?.focus());
    } else if (!palette.open && dialog.open) {
      dialog.close();
    }
  });

  // Keep the active row visible.
  $effect(() => {
    void active;
    void tick().then(() => dialog?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
  });

  function run(cmd: PaletteCommand | undefined) {
    if (!cmd) return;
    palette.open = false;
    // Let the dialog close and focus settle before the action moves focus.
    setTimeout(cmd.run, 0);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      active = Math.min(active + 1, results.length - 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      run(results[active]);
    } else if (e.key === 'a' && e.altKey && customer) {
      e.preventDefault();
      everywhere = !everywhere;
      active = 0;
    }
  }
</script>

<dialog
  bind:this={dialog}
  onclose={() => (palette.open = false)}
  aria-label="Command palette"
  class="mx-auto mt-[12vh] w-full max-w-xl rounded-2xl border border-line bg-surface p-0 text-fg shadow-2xl backdrop:bg-black/30"
>
  <div class="flex items-center gap-2.5 border-b border-line px-4 py-3">
    <Icon name="search" class="text-subtle" />
    <input
      bind:this={input}
      bind:value={query}
      oninput={() => (active = 0)}
      {onkeydown}
      class="flex-1 bg-transparent text-[15px] outline-none placeholder:text-subtle"
      placeholder="Search customers, series, meetings, actions…"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant={results[active] ? `palette-${active}` : undefined}
      autocomplete="off"
    />
    {#if customer}
      <button
        type="button"
        class="chip shrink-0 {scoped ? 'bg-accent-soft text-accent' : ''}"
        aria-pressed={scoped}
        title="Option+A switches between this customer and all customers"
        onclick={() => {
          everywhere = !everywhere;
          active = 0;
          input?.focus();
        }}
      >
        {scoped ? `${customer.label} only` : 'All customers'} <span class="kbd">⌥A</span>
      </button>
    {/if}
    <span class="kbd">Esc</span>
  </div>
  <ul id="palette-list" role="listbox" class="max-h-[50vh] overflow-y-auto p-1.5">
    {#each results as cmd, i (cmd.id)}
      <li
        id="palette-{i}"
        role="option"
        aria-selected={i === active}
        class="flex cursor-default items-center gap-3 rounded-lg px-3 py-2 text-sm {i === active ? 'bg-surface-2' : ''}"
        onmousemove={() => (active = i)}
        onmousedown={(e) => {
          e.preventDefault();
          run(cmd);
        }}
      >
        <span class="min-w-0 flex-1 truncate">{cmd.label}</span>
        {#if cmd.hint}<span class="kbd">{cmd.hint}</span>{/if}
        <span class="w-16 text-right text-xs text-subtle">{cmd.group}</span>
      </li>
    {:else}
      <li class="px-3 py-6 text-center text-sm text-muted">No matches</li>
    {/each}
  </ul>
</dialog>
