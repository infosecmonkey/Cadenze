<script lang="ts">
  import { sideLabel } from '../company.svelte';
  import { tick } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import { api } from '../api';
  import { fuzzyFilter } from '../fuzzy';
  import { toast } from '../state.svelte';
  import { errorMessage, JOIN_MODES, roleLabel, TEAMS, type JoinMode, type Team } from '../types';
  import type { WorkspaceState } from './state.svelte';

  let { w }: { w: WorkspaceState } = $props();

  let section: HTMLElement | undefined = $state();
  let query = $state('');
  let newTeam = $state<Team>('Customer');
  let active = $state(0);
  // The list opens on focus, so people can be picked without typing.
  let open = $state(false);

  const listed = $derived(new Set(w.ws!.roll_call.map((r) => r.contact_id)));
  const groups = $derived(
    TEAMS.map((team) => ({
      team,
      rows: w.ws!.roll_call.filter((r) => w.contactsById[r.contact_id]?.team === team),
    })).filter((g) => g.rows.length),
  );
  // Everyone not on the roll call yet (shared contacts first); typing narrows it.
  const candidates = $derived(w.liveContacts.filter((c) => !listed.has(c.id)));
  const matches = $derived(
    (query.trim() ? fuzzyFilter(candidates, query, (c) => `${c.full_name} ${c.organization}`) : candidates).slice(0, 50),
  );

  // Focus the first checkbox when roll call opens, so check-in is keyboard-first.
  $effect(() => {
    if (w.rollCallOpen && section) {
      void tick().then(() => section?.querySelector<HTMLInputElement>('input[type=checkbox]')?.focus());
    }
  });

  async function addFromField() {
    const pick = matches[active];
    const name = query.trim();
    // "Add as new" needs a name to create the contact with.
    if (!pick && !name) return;
    try {
      const id = pick ? pick.id : (await api.createContact(w.ws!.customer.id, { team: newTeam, full_name: name, organization: '', title: '', email: '', phone: '', notes: '' })).id;
      if (!pick) await w.load(); // pick up the new contact
      await w.addAttendee(id);
      query = '';
      active = 0;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void addFromField();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      open = true;
      // The last option (index = matches.length) adds a new contact.
      active = Math.min(active + 1, matches.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === 'Escape' && open) {
      // Close the list first; a second Esc leaves as usual.
      e.preventDefault();
      e.stopPropagation();
      open = false;
    }
  }

  const time = (iso: string) => new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
</script>

<section bind:this={section} class="border-b border-line bg-surface px-8 py-5" aria-label="Roll call">
  <div class="mb-4 flex items-center justify-between">
    <h2 class="card-title">Roll call</h2>
    <button class="btn" onclick={() => (w.rollCallOpen = false)}>Done</button>
  </div>

  {#if groups.length === 0}
    <p class="mb-4 text-sm text-muted">No stakeholders on this series yet. Add attendees below.</p>
  {/if}
  <div class="grid grid-cols-3 gap-6">
    {#each groups as g (g.team)}
      <fieldset>
        <legend class="mb-2"><Badge team={g.team} /></legend>
        <ul class="space-y-1">
          {#each g.rows as r (r.contact_id)}
            <li>
              <label class="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 hover:bg-surface-2 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring">
                <input
                  type="checkbox"
                  class="size-4 accent-(--accent) focus-visible:outline-none"
                  checked={r.present}
                  onchange={(e) => w.setPresent(r.contact_id, e.currentTarget.checked)}
                />
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-sm {r.present ? 'font-medium' : 'text-muted'}">{w.contactName(r.contact_id)}</span>
                  <span class="block truncate text-xs text-subtle">{r.role ? roleLabel(r.role) : 'Walk-in'}</span>
                </span>
                {#if r.checked_in_at}
                  <span class="text-xs text-subtle tabular-nums">{time(r.checked_in_at)}</span>
                {/if}
              </label>
              {#if r.present}
                <!-- How they joined; starts with the series' usual mode. -->
                <select
                  class="ml-9 mt-0.5 rounded-md border border-line bg-surface px-1.5 py-0.5 text-xs text-muted"
                  aria-label="How {w.contactName(r.contact_id)} joined"
                  value={r.join_mode ?? 'Web'}
                  onchange={(e) => w.setJoinMode(r.contact_id, e.currentTarget.value as JoinMode)}
                >
                  {#each JOIN_MODES as j (j.value)}<option value={j.value}>{j.label}</option>{/each}
                </select>
              {/if}
            </li>
          {/each}
        </ul>
      </fieldset>
    {/each}
  </div>

  <div class="relative mt-4 flex max-w-xl items-end gap-2">
    <div class="flex-1">
      <label class="label" for="rc-add">Add attendee</label>
      <input
        id="rc-add"
        class="input"
        bind:value={query}
        placeholder="Pick someone, or type a name to find or add them"
        autocomplete="off"
        role="combobox"
        aria-expanded={open}
        aria-controls="rc-add-list"
        onfocus={() => (open = true)}
        onclick={() => (open = true)}
        onblur={() => setTimeout(() => (open = false), 120)}
        oninput={() => {
          active = 0;
          open = true;
        }}
        {onkeydown}
      />
    </div>
    <select class="input w-32" aria-label="Side for a new contact" bind:value={newTeam}>
      {#each TEAMS as t (t)}<option value={t}>{sideLabel(t)}</option>{/each}
    </select>
    {#if open}
      <ul id="rc-add-list" role="listbox" class="absolute top-full left-0 z-20 mt-1 max-h-72 w-[calc(100%-8.5rem)] overflow-y-auto rounded-xl border border-line bg-surface p-1 shadow-lg">
        {#each matches as c, i (c.id)}
          <!-- Mouse picks too; mousedown keeps focus in the field. -->
          <li
            role="option"
            aria-selected={i === active}
            class="cursor-default rounded-lg px-2.5 py-1.5 text-sm {i === active ? 'bg-surface-2' : ''}"
            onmousemove={() => (active = i)}
            onmousedown={(e) => {
              e.preventDefault();
              active = i;
              void addFromField();
            }}
          >
            {c.full_name} <span class="text-xs text-subtle">· {c.customer_id === null ? 'Shared · ' : ''}{sideLabel(c.team)}{c.organization ? ` · ${c.organization}` : ''}</span>
          </li>
        {/each}
        <li
          role="option"
          aria-selected={active >= matches.length}
          class="cursor-default rounded-lg px-2.5 py-1.5 text-sm {active >= matches.length ? 'bg-surface-2' : ''}"
          onmousemove={() => (active = matches.length)}
          onmousedown={(e) => {
            e.preventDefault();
            active = matches.length;
            void addFromField();
          }}
        >
          {#if query.trim()}
            + Add as new {newTeam === 'Internal' ? sideLabel(newTeam) : newTeam.toLowerCase()} contact “{query.trim()}”
          {:else}
            <span class="text-muted">+ Add as new contact: type their name above</span>
          {/if}
        </li>
      </ul>
    {/if}
  </div>
</section>
