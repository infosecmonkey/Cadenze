<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import Badge from '../components/Badge.svelte';
  import { api } from '../api';
  import {
    errorMessage,
    ROLES,
    TEAMS,
    type Contact,
    type SeriesContact,
    type SeriesDistribution,
    type StakeholderRole,
  } from '../types';

  interface Props {
    open: boolean;
    seriesId: string;
    contacts: Contact[];
    stakeholders: SeriesContact[];
    distribution: SeriesDistribution[];
    /** A one-off meeting: the people of this meeting, not of a series. */
    oneOff?: boolean;
    onsaved: () => void;
  }
  let { open = $bindable(), seriesId, contacts, stakeholders, distribution, oneOff = false, onsaved }: Props =
    $props();

  // Per contact: its role in the series ('' = not involved) and whether it
  // receives the minutes by default.
  let roles = $state<Record<string, StakeholderRole | ''>>({});
  let receives = $state<Record<string, boolean>>({});
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    roles = Object.fromEntries(contacts.map((c) => [c.id, stakeholders.find((s) => s.contact_id === c.id)?.role ?? '']));
    receives = Object.fromEntries(contacts.map((c) => [c.id, distribution.some((d) => d.contact_id === c.id)]));
    error = '';
  });

  const grouped = $derived(
    TEAMS.map((team) => ({ team, people: contacts.filter((c) => c.team === team) })).filter((g) => g.people.length),
  );

  async function save() {
    busy = true;
    error = '';
    try {
      const entries = contacts
        .filter((c) => roles[c.id])
        .map((c) => ({ contact_id: c.id, role: roles[c.id] as StakeholderRole }));
      await api.setStakeholders(seriesId, entries);
      await api.setDistribution(seriesId, contacts.filter((c) => receives[c.id]).map((c) => c.id));
      open = false;
      onsaved();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title={oneOff ? 'Meeting people' : 'Series people'}
  description={oneOff
    ? 'Choose who is in this meeting and who receives the minutes.'
    : 'Choose who is involved in this series and who receives the minutes by default.'}
  wide
  {busy}
  {error}
  onsubmit={save}
>
  {#if contacts.length === 0}
    <p class="text-sm text-muted">This customer has no contacts yet. Add contacts first.</p>
  {/if}
  {#each grouped as g (g.team)}
    <section>
      <h3 class="mb-2"><Badge team={g.team} /></h3>
      <div class="divide-y divide-line rounded-xl border border-line">
        {#each g.people as c (c.id)}
          <div class="grid grid-cols-[1fr_11rem_8.5rem] items-center gap-3 px-3.5 py-2">
            <div class="min-w-0">
              <div class="truncate text-sm font-medium">{c.full_name}</div>
              <div class="truncate text-xs text-muted">{[c.title, c.organization].filter(Boolean).join(' · ')}</div>
            </div>
            <select class="input py-1.5" aria-label="Role for {c.full_name}" bind:value={roles[c.id]}>
              <option value="">{oneOff ? 'Not in meeting' : 'Not in series'}</option>
              {#each ROLES as r (r.value)}
                <option value={r.value}>{r.label}</option>
              {/each}
            </select>
            <label class="flex items-center gap-2 text-sm text-muted">
              <input type="checkbox" class="size-4 accent-(--accent)" bind:checked={receives[c.id]} />
              Gets minutes
            </label>
          </div>
        {/each}
      </div>
    </section>
  {/each}
</Modal>
