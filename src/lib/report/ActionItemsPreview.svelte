<script lang="ts">
  import { untrack } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import Icon from '../components/Icon.svelte';
  import { api } from '../api';
  import { toast } from '../state.svelte';
  import { errorMessage, type ActionPerson, type ActionScope } from '../types';

  interface Props {
    meetingId: string;
    /** Changes when the minutes are reloaded, so this reloads too. */
    refresh: unknown;
    onsend: () => void;
  }
  let { meetingId, refresh, onsend }: Props = $props();

  // Everyone's action items at a glance, as each person would get them.
  let scope = $state<ActionScope>('ThisMeeting');
  let people = $state<ActionPerson[]>([]);
  let loaded = $state(false);
  let opening = $state(false);

  async function load() {
    try {
      people = await api.actionItems(meetingId, scope);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      loaded = true;
    }
  }

  $effect(() => {
    void [refresh, scope];
    untrack(() => void load());
  });

  async function openPdf() {
    opening = true;
    try {
      await api.openActionItemsPdf(meetingId, scope);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      opening = false;
    }
  }

  const count = $derived(people.reduce((n, p) => n + p.items.length, 0));
</script>

<section class="card" aria-labelledby="action-items-title">
  <div class="mb-1 flex flex-wrap items-center gap-2">
    <h2 id="action-items-title" class="card-title flex-1">Action items</h2>
    <div class="flex rounded-lg border border-line p-0.5 text-xs" role="group" aria-label="Which tasks">
      {#each [{ v: 'ThisMeeting', l: 'From this meeting' }, { v: 'AllOpen', l: 'All open' }] as o (o.v)}
        <button
          class="rounded-md px-2 py-0.5 {scope === o.v ? 'bg-accent-soft font-medium text-fg' : 'text-muted hover:text-fg'}"
          aria-pressed={scope === o.v}
          onclick={() => (scope = o.v as ActionScope)}>{o.l}</button
        >
      {/each}
    </div>
    <button class="btn py-1 text-xs" onclick={openPdf} disabled={opening || !people.length}><Icon name="file" size={13} /> {opening ? 'Opening…' : 'Open PDF'}</button>
    <button class="btn py-1 text-xs" onclick={onsend} disabled={!people.length}><Icon name="send" size={13} /> Send</button>
  </div>
  <p class="mb-4 text-xs text-muted">
    Each owner's open tasks, as they'd get them. Closed tasks are left out.
    {#if people.length}{people.length} {people.length === 1 ? 'person' : 'people'}, {count} {count === 1 ? 'item' : 'items'}.{/if}
  </p>

  {#if loaded && !people.length}
    <p class="text-sm text-subtle">{scope === 'ThisMeeting' ? 'Nobody has open action items from this meeting.' : 'Nobody has open action items in this series.'}</p>
  {/if}
  <div class="space-y-5" data-testid="action-items-preview">
    {#each people as p (p.contact_id)}
      <div>
        <div class="mb-1.5 flex items-baseline gap-2 border-b border-line pb-1">
          <span class="font-semibold">{p.name}</span>
          <Badge team={p.team} />
          <span class="truncate text-xs text-subtle">{p.email}</span>
        </div>
        <ul class="space-y-2">
          {#each p.items as i (i.key)}
            <li class="text-sm">
              <div class="flex items-baseline gap-2">
                <span class="font-mono text-xs text-muted">{i.key}</span>
                <span class="min-w-0 flex-1 font-medium">
                  {i.title}
                  {#if i.supporting}<span class="font-normal text-subtle">(supporting)</span>{/if}
                  {#if i.via_team}<span class="font-normal text-subtle">(via {i.via_team})</span>{/if}
                </span>
                <span class="shrink-0 text-xs text-muted tabular-nums">{i.status} · {i.percent}%</span>
              </div>
              <p class="text-xs {i.overdue ? 'font-medium text-danger' : 'text-muted'}">
                {i.due ? (i.overdue ? `Overdue, was due ${i.due}` : `Due ${i.due}`) : 'No due date'}
              </p>
              {#if i.latest_update}
                <p class="mt-0.5 border-l-2 border-line pl-2 text-xs"><span class="text-muted">Latest update:</span> {i.latest_update}</p>
              {/if}
              {#each i.next_steps as s, n (n)}
                <p class="mt-0.5 pl-2.5 text-xs"><span class="text-muted">Next step:</span> {s}</p>
              {/each}
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  </div>
</section>
