<script lang="ts" module>
  export interface PickerItem {
    id: string;
    label: string;
    sublabel?: string;
  }
</script>

<script lang="ts">
  import { fuzzyFilter } from '../fuzzy';
  import Icon from './Icon.svelte';

  interface Props {
    /** Choosable items. Selected ids not in here still render (e.g. removed contacts). */
    items: PickerItem[];
    selected: string[];
    label: string;
    placeholder?: string;
    /** First selected id is the primary; others can be promoted. */
    primaryMode?: boolean;
    /** Resolves a label for a selected id that is not in `items`. */
    labelFor?: (id: string) => string;
    /** In primary mode, which ids may be primary (teams can't); the first such one is. */
    canBePrimary?: (id: string) => boolean;
    onchange: (ids: string[]) => void;
  }
  let {
    items,
    selected,
    label,
    placeholder = 'Type to search…',
    primaryMode = false,
    labelFor,
    canBePrimary = () => true,
    onchange,
  }: Props = $props();
  const primaryId = $derived(primaryMode ? selected.find((id) => canBePrimary(id)) : undefined);

  const uid = `picker-${Math.random().toString(36).slice(2)}`;
  let query = $state('');
  let open = $state(false);
  let active = $state(0);
  let input: HTMLInputElement | undefined = $state();

  const matches = $derived(
    fuzzyFilter(
      items.filter((i) => !selected.includes(i.id)),
      query,
      (i) => `${i.label} ${i.sublabel ?? ''}`,
    ).slice(0, 50),
  );
  const nameOf = (id: string) => items.find((i) => i.id === id)?.label ?? labelFor?.(id) ?? id;

  function add(item: PickerItem | undefined) {
    if (!item) return;
    onchange([...selected, item.id]);
    query = '';
    active = 0;
    input?.focus();
  }

  function remove(id: string) {
    onchange(selected.filter((s) => s !== id));
    input?.focus();
  }

  function promote(id: string) {
    onchange([id, ...selected.filter((s) => s !== id)]);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      open = true;
      active = Math.min(active + 1, matches.length - 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === 'Enter') {
      // Never submit a surrounding form from here.
      e.preventDefault();
      if (query.trim() || open) add(matches[active]);
    } else if (e.key === 'Escape' && open) {
      // Close the list only; the editor gets the next Esc.
      e.preventDefault();
      e.stopPropagation();
      open = false;
    } else if (e.key === 'Backspace' && !query && selected.length) {
      remove(selected[selected.length - 1]!);
    }
  }
</script>

<div class="relative">
  <span class="label" id="{uid}-label">{label}</span>
  <div class="input flex min-h-10 flex-wrap items-center gap-1.5 py-1.5 focus-within:border-accent">
    {#each selected as id (id)}
      {@const primary = id === primaryId}
      <span class="inline-flex items-center gap-1 rounded-md py-0.5 pr-0.5 pl-2 text-xs font-medium {primary ? 'bg-accent-soft text-accent' : 'bg-surface-2'}">
        {#if primary}<span aria-hidden="true">★</span>{/if}
        {nameOf(id)}
        {#if primary}<span class="sr-only">(primary)</span>{/if}
        {#if primaryMode && !primary && canBePrimary(id)}
          <button type="button" class="rounded px-0.5 text-subtle hover:text-fg" aria-label="Make {nameOf(id)} primary" title="Make primary" onclick={() => promote(id)}>☆</button>
        {/if}
        <button type="button" class="rounded p-0.5 text-subtle hover:text-fg" aria-label="Remove {nameOf(id)}" onclick={() => remove(id)}>
          <Icon name="x" size={12} />
        </button>
      </span>
    {/each}
    <input
      bind:this={input}
      bind:value={query}
      class="min-w-24 flex-1 bg-transparent text-sm outline-none placeholder:text-subtle"
      role="combobox"
      aria-labelledby="{uid}-label"
      aria-expanded={open && matches.length > 0}
      aria-controls="{uid}-list"
      aria-autocomplete="list"
      aria-activedescendant={open && matches[active] ? `${uid}-opt-${active}` : undefined}
      placeholder={selected.length ? '' : placeholder}
      autocomplete="off"
      oninput={() => {
        open = true;
        active = 0;
      }}
      onfocus={() => (open = true)}
      onblur={() => setTimeout(() => (open = false), 120)}
      {onkeydown}
    />
  </div>
  {#if open && matches.length}
    <ul id="{uid}-list" role="listbox" class="absolute z-20 mt-1 max-h-64 w-full overflow-y-auto rounded-xl border border-line bg-surface p-1 shadow-lg">
      {#each matches as item, i (item.id)}
        <li
          id="{uid}-opt-{i}"
          role="option"
          aria-selected={i === active}
          class="flex cursor-default items-baseline justify-between gap-3 rounded-lg px-2.5 py-1.5 text-sm {i === active ? 'bg-surface-2' : ''}"
          onmousedown={(e) => {
            e.preventDefault();
            add(item);
          }}
        >
          <span class="truncate">{item.label}</span>
          {#if item.sublabel}<span class="truncate text-xs text-subtle">{item.sublabel}</span>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if primaryMode}
    <p class="mt-1 text-xs text-subtle">First person added is primary. Enter adds, Backspace removes the last.</p>
  {/if}
</div>
