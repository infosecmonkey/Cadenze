<script lang="ts">
  import { sideLabel } from '../company.svelte';
  import { TEAMS, type Contact } from '../types';

  interface Props {
    id: string;
    label: string;
    /** The customer's contacts, including shared ones. */
    contacts: Contact[];
    value: string | null;
    /** What "no owner of its own" means here, e.g. "Series owner (Sam)". */
    noneLabel: string;
  }
  let { id, label, contacts, value = $bindable(), noneLabel }: Props = $props();

  // Shared contacts (you, your account manager) come first: they own most things.
  const live = $derived(contacts.filter((c) => !c.deleted_at));
  const shared = $derived(live.filter((c) => c.customer_id === null));
  const groups = $derived(
    TEAMS.map((team) => ({ team, people: live.filter((c) => c.customer_id !== null && c.team === team) })).filter((g) => g.people.length),
  );
</script>

<div>
  <label class="label" for={id}>{label}</label>
  <select {id} class="input" value={value ?? ''} onchange={(e) => (value = e.currentTarget.value || null)}>
    <option value="">{noneLabel}</option>
    {#if shared.length}
      <optgroup label="Shared with all customers">
        {#each shared as c (c.id)}<option value={c.id}>{c.full_name}</option>{/each}
      </optgroup>
    {/if}
    {#each groups as g (g.team)}
      <optgroup label={sideLabel(g.team)}>
        {#each g.people as c (c.id)}<option value={c.id}>{c.full_name}</option>{/each}
      </optgroup>
    {/each}
  </select>
</div>
