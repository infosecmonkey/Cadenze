<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import MeetingForm from '../forms/MeetingForm.svelte';
  import { api } from '../api';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, type Contact, type Meeting, type MeetingSeries } from '../types';

  let { seriesId }: { seriesId: string } = $props();

  let series = $state<MeetingSeries | null>(null);
  let meetings = $state<Meeting[]>([]);
  let contacts = $state<Contact[]>([]);
  let adding = $state(false);
  // A meeting's own owner, or the series owner.
  const ownerOf = (m: Meeting) => contacts.find((c) => c.id === (m.owner_contact_id ?? series?.owner_contact_id))?.full_name ?? '';

  onMount(async () => {
    try {
      [series, meetings] = await Promise.all([api.getSeries(seriesId), api.listMeetings(seriesId)]);
      contacts = await api.listContacts(series.customer_id);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  });
</script>

{#if series}
  <div class="page">
    <PageHeader title="Meetings">
      {#snippet subtitle()}<span>{series?.name}</span>{/snippet}
      {#snippet actions()}
        <button class="btn btn-primary" onclick={() => (adding = true)}><Icon name="plus" /> New meeting</button>
      {/snippet}
    </PageHeader>

    {#if meetings.length === 0}
      <EmptyState icon="meetings" title="No meetings yet" text="Schedule a meeting to start taking roll call, tasks and notes." />
    {:else}
      <div class="overflow-hidden rounded-2xl border border-line bg-surface">
        <table class="w-full text-sm">
          <thead class="border-b border-line text-left text-xs text-subtle">
            <tr>
              <th class="px-4 py-2.5 font-medium">When</th>
              <th class="px-4 py-2.5 font-medium">Title</th>
              <th class="px-4 py-2.5 font-medium">Owner</th>
              <th class="px-4 py-2.5 font-medium">Status</th>
              <th class="px-4 py-2.5"><span class="sr-only">Open</span></th>
            </tr>
          </thead>
          <tbody class="divide-y divide-line">
            {#each meetings as m (m.id)}
              <tr class="hover:bg-surface-2/50">
                <td class="px-4 py-3 tabular-nums">{formatDateTime(m.scheduled_at)}</td>
                <td class="px-4 py-3 text-muted">{m.title}</td>
                <td class="px-4 py-3 text-muted">{ownerOf(m)}</td>
                <td class="px-4 py-3"><Badge status={m.status} /></td>
                <td class="px-4 py-2 text-right">
                  <button class="btn btn-ghost py-1 text-xs" onclick={() => nav.go({ kind: 'meeting', meetingId: m.id })}>
                    Open <Icon name="arrow" size={13} />
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>

  <MeetingForm
    bind:open={adding}
    {series}
    onsaved={async (m) => {
      await nav.refresh();
      nav.go({ kind: 'meeting', meetingId: m.id });
    }}
  />
{/if}
