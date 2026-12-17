<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import CustomerForm from '../forms/CustomerForm.svelte';
  import MeetingForm from '../forms/MeetingForm.svelte';
  import SeriesForm from '../forms/SeriesForm.svelte';
  import { api } from '../api';
  import { exportBundleTo } from '../files';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import { cadenceLabel, errorMessage, TEAMS, type Contact, type Customer, type MeetingSeries, type NavMeeting } from '../types';

  let { customerId }: { customerId: string } = $props();

  let customer = $state<Customer | null>(null);
  let contacts = $state<Contact[]>([]);
  let allSeries = $state<MeetingSeries[]>([]);
  /** Real series; one-off meetings' hidden series are listed separately. */
  const series = $derived(allSeries.filter((s) => !s.one_off));
  let editing = $state(false);
  let deleting = $state(false);
  let addingSeries = $state(false);
  let addingOneOff = $state(false);

  const navSeries = $derived(nav.customers.find((c) => c.id === customerId)?.series ?? []);
  const meetingCounts = $derived(Object.fromEntries(navSeries.map((s) => [s.id, s.meetings.length])));
  /** One-off meetings, newest first. */
  const oneOffs = $derived(
    navSeries
      .filter((s) => s.one_off)
      .flatMap((s) => s.meetings)
      .sort((a: NavMeeting, b: NavMeeting) => b.scheduled_at.localeCompare(a.scheduled_at)),
  );

  async function load() {
    try {
      [customer, contacts, allSeries] = await Promise.all([
        api.getCustomer(customerId),
        api.listContacts(customerId),
        api.listSeries(customerId),
      ]);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  onMount(load);

  async function remove() {
    await api.deleteCustomer(customerId);
    await nav.refresh();
    toast.success(`${customer?.name} deleted`);
    nav.go({ kind: 'home' });
  }
</script>

{#if customer}
  <div class="page">
    <PageHeader title={customer.name}>
      {#snippet subtitle()}
        <span class="chip font-mono">{customer?.short_code}</span>
        <span>{contacts.length} contacts · {series.length} series{oneOffs.length ? ` · ${oneOffs.length} one-off` : ''}</span>
      {/snippet}
      {#snippet actions()}
        <button class="btn" onclick={() => exportBundleTo({ kind: 'Customer', id: customerId }, `${customer!.short_code}-${customer!.name}`)} title="Export the whole customer as a .cadenze bundle for a colleague">Export…</button>
        <button class="btn" onclick={() => (editing = true)}><Icon name="pencil" /> Edit</button>
        <button class="btn btn-ghost btn-icon text-danger" aria-label="Delete customer" title="Delete customer" onclick={() => (deleting = true)}>
          <Icon name="trash" />
        </button>
      {/snippet}
    </PageHeader>

    {#if customer.notes}
      <p class="card mb-6 text-sm whitespace-pre-wrap text-muted">{customer.notes}</p>
    {/if}

    <div class="grid grid-cols-3 gap-5">
      <section class="col-span-2">
        <div class="mb-3 flex items-center justify-between">
          <h2 class="card-title"><Icon name="series" /> Meeting series</h2>
          <div class="flex gap-2">
            <button class="btn" onclick={() => (addingOneOff = true)} title="A single meeting that isn't part of a series"><Icon name="plus" /> One-off meeting</button>
            <button class="btn btn-primary" onclick={() => (addingSeries = true)}><Icon name="plus" /> New series</button>
          </div>
        </div>
        {#if series.length === 0}
          <EmptyState icon="series" title="No series yet" text="A series groups recurring meetings, like a bi-weekly project sync or a QBR." />
        {:else}
          <div class="grid grid-cols-2 gap-3">
            {#each series as s (s.id)}
              <button
                class="card group text-left transition hover:-translate-y-0.5 hover:shadow-md"
                onclick={() => nav.go({ kind: 'series', seriesId: s.id })}
              >
                <div class="mb-3 flex items-center justify-between">
                  <span class="chip">{cadenceLabel(s.cadence)}</span>
                  <Icon name="arrow" class="text-subtle opacity-0 transition group-hover:opacity-100" />
                </div>
                <div class="font-semibold">{s.name}</div>
                <div class="mt-1 text-xs text-muted">{meetingCounts[s.id] ?? 0} meetings</div>
              </button>
            {/each}
          </div>
        {/if}

        {#if oneOffs.length}
          <h2 class="card-title mt-6 mb-3"><Icon name="meetings" /> One-off meetings</h2>
          <ul class="card -mx-0 divide-y divide-line py-1">
            {#each oneOffs as m (m.id)}
              <li>
                <button class="flex w-full items-center gap-4 rounded-lg px-2 py-2.5 text-left hover:bg-surface-2" onclick={() => nav.go({ kind: 'meeting', meetingId: m.id })}>
                  <span class="w-52 shrink-0 tabular-nums">{formatDateTime(m.scheduled_at)}</span>
                  <span class="min-w-0 flex-1 truncate">{m.title}</span>
                  <Badge status={m.status} />
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="card h-fit">
        <div class="mb-3 flex items-center justify-between">
          <h2 class="card-title"><Icon name="contacts" /> Contacts</h2>
          <button class="btn btn-ghost py-1 text-xs" onclick={() => nav.go({ kind: 'contacts', customerId })}>
            Manage <Icon name="arrow" size={13} />
          </button>
        </div>
        <ul class="space-y-2">
          {#each TEAMS as team (team)}
            <li class="flex items-center justify-between text-sm">
              <Badge {team} />
              <span class="tabular-nums text-muted">{contacts.filter((c) => c.team === team).length}</span>
            </li>
          {/each}
        </ul>
      </section>
    </div>
  </div>

  <CustomerForm
    bind:open={editing}
    {customer}
    onsaved={async (c) => {
      customer = c;
      await nav.refresh();
      toast.success('Customer saved');
    }}
  />
  <SeriesForm
    bind:open={addingSeries}
    {customerId}
    onsaved={async (s) => {
      await nav.refresh();
      nav.go({ kind: 'series', seriesId: s.id });
    }}
  />
  <MeetingForm
    bind:open={addingOneOff}
    {customerId}
    onsaved={async (m) => {
      await nav.refresh();
      nav.go({ kind: 'meeting', meetingId: m.id });
    }}
  />
  <ConfirmDialog
    bind:open={deleting}
    title="Delete {customer.name}?"
    description="This removes the customer with all of its contacts, series and meetings, one-off meetings included."
    onconfirm={remove}
  />
{/if}
