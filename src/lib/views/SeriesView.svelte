<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import MeetingForm from '../forms/MeetingForm.svelte';
  import PeopleForm from '../forms/PeopleForm.svelte';
  import SeriesForm from '../forms/SeriesForm.svelte';
  import TeamForm from '../forms/TeamForm.svelte';
  import { api } from '../api';
  import { exportBundleTo } from '../files';
  import CsvImportDialog from '../import/CsvImportDialog.svelte';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import {
    cadenceLabel,
    errorMessage,
    roleLabel,
    TEAMS,
    type Contact,
    type Meeting,
    type MeetingSeries,
    type SeriesContact,
    type SeriesDistribution,
    type TeamView,
  } from '../types';

  let { seriesId }: { seriesId: string } = $props();

  let series = $state<MeetingSeries | null>(null);
  let contacts = $state<Contact[]>([]);
  let stakeholders = $state<SeriesContact[]>([]);
  let distribution = $state<SeriesDistribution[]>([]);
  let meetings = $state<Meeting[]>([]);
  let editing = $state(false);
  /** Making a one-off meeting into a series. */
  let converting = $state(false);
  let deleting = $state(false);
  let editingPeople = $state(false);
  let addingMeeting = $state(false);
  let csvOpen = $state(false);
  let teams = $state<TeamView[]>([]);
  let teamFormOpen = $state(false);
  let editingTeam = $state<TeamView | null>(null);
  let deletingTeam = $state<TeamView | null>(null);
  let teamConfirmOpen = $state(false);
  const nameOf = (id: string) => contacts.find((c) => c.id === id)?.full_name ?? 'Removed contact';

  const people = $derived(
    TEAMS.map((team) => ({
      team,
      rows: stakeholders
        .map((s) => ({ link: s, contact: contacts.find((c) => c.id === s.contact_id) }))
        .filter((r): r is { link: SeriesContact; contact: Contact } => r.contact?.team === team),
    })).filter((g) => g.rows.length),
  );
  const owner = $derived(contacts.find((c) => c.id === series?.owner_contact_id)?.full_name);
  const recipients = $derived(
    distribution.map((d) => contacts.find((c) => c.id === d.contact_id)).filter((c): c is Contact => !!c),
  );

  async function load() {
    try {
      series = await api.getSeries(seriesId);
      [contacts, stakeholders, distribution, meetings, teams] = await Promise.all([
        api.listContacts(series.customer_id),
        api.listStakeholders(seriesId),
        api.listDistribution(seriesId),
        api.listMeetings(seriesId),
        api.listTeams(seriesId),
      ]);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  onMount(load);

  async function removeTeam() {
    if (!deletingTeam) return;
    await api.deleteTeam(deletingTeam.id);
    toast.success(`${deletingTeam.name} deleted`);
    await load();
  }

  async function remove() {
    const customerId = series!.customer_id;
    await api.deleteSeries(seriesId);
    await nav.refresh();
    toast.success(`${series?.name} deleted`);
    nav.go({ kind: 'customer', customerId });
  }
</script>

{#snippet section(title: string, body: string, empty: string)}
  <section class="card">
    <h2 class="card-title mb-2">{title}</h2>
    {#if body}
      <div class="text-sm leading-relaxed whitespace-pre-wrap text-muted">{body}</div>
    {:else}
      <p class="text-sm text-subtle">{empty}</p>
    {/if}
  </section>
{/snippet}

{#if series}
  <div class="page">
    <PageHeader title={series.name}>
      {#snippet subtitle()}
        {#if series!.one_off}
          <span class="chip">One-off meeting</span>
          {#if meetings[0]}<span>{formatDateTime(meetings[0].scheduled_at)}</span>{/if}
        {:else}
          <span class="chip">{cadenceLabel(series!.cadence)}</span>
          <span>{meetings.length} meetings</span>
        {/if}
        {#if owner}<span>· Owner: {owner}</span>{/if}
      {/snippet}
      {#snippet actions()}
        <button class="btn" onclick={() => (csvOpen = true)} title="Import tasks from a CSV file">Import CSV</button>
        <button class="btn" onclick={() => exportBundleTo({ kind: 'Series', id: seriesId }, series!.name)} title="Export as a .cadenze bundle for a colleague">Export…</button>
        {#if series!.one_off}
          <button class="btn" onclick={() => (converting = true)} title="Turn this meeting into the first meeting of a series; its open tasks carry forward">
            <Icon name="series" /> Make it a series
          </button>
          {#each meetings.slice(0, 1) as first (first.id)}
            <button class="btn btn-primary" onclick={() => nav.go({ kind: 'meeting', meetingId: first.id })}>Open meeting <Icon name="arrow" size={13} /></button>
          {/each}
        {:else}
          <button class="btn" onclick={() => (editing = true)}><Icon name="pencil" /> Edit</button>
          <button class="btn btn-primary" onclick={() => (addingMeeting = true)}><Icon name="plus" /> New meeting</button>
        {/if}
        <button
          class="btn btn-ghost btn-icon text-danger"
          aria-label={series!.one_off ? 'Delete meeting' : 'Delete series'}
          title={series!.one_off ? 'Delete meeting' : 'Delete series'}
          onclick={() => (deleting = true)}
        >
          <Icon name="trash" />
        </button>
      {/snippet}
    </PageHeader>

    <div class="grid grid-cols-2 gap-5">
      {@render section('Goals', series.goals, 'No goals written yet.')}
      {@render section('Intent', series.intent, 'No intent written yet.')}

      <section class="card col-span-2">
        <div class="mb-4 flex items-center justify-between">
          <h2 class="card-title"><Icon name="contacts" /> People</h2>
          <button class="btn" onclick={() => (editingPeople = true)}>Manage people</button>
        </div>
        {#if people.length === 0}
          <p class="text-sm text-subtle">No stakeholders yet. Use “Manage people” to pick contacts for this {series.one_off ? 'meeting' : 'series'}.</p>
        {:else}
          <div class="grid grid-cols-3 gap-5">
            {#each people as g (g.team)}
              <div>
                <div class="mb-2"><Badge team={g.team} /></div>
                <ul class="space-y-1.5">
                  {#each g.rows as r (r.link.id)}
                    <li class="text-sm">
                      <span class="font-medium">{r.contact.full_name}</span>
                      <span class="text-xs text-muted"> · {roleLabel(r.link.role)}</span>
                    </li>
                  {/each}
                </ul>
              </div>
            {/each}
          </div>
        {/if}
        <div class="mt-5 flex items-start gap-2 border-t border-line pt-4 text-sm">
          <Icon name="send" class="mt-0.5 text-subtle" />
          <span class="text-muted">
            <span class="font-medium text-fg">Minutes go to:</span>
            {recipients.length ? recipients.map((c) => c.full_name).join(', ') : 'nobody yet'}
          </span>
        </div>
      </section>

      <section class="card col-span-2" aria-labelledby="teams-heading">
        <div class="mb-3 flex items-center justify-between">
          <h2 id="teams-heading" class="card-title"><Icon name="contacts" /> Teams</h2>
          <button
            class="btn"
            onclick={() => {
              editingTeam = null;
              teamFormOpen = true;
            }}
          >
            <Icon name="plus" /> New team
          </button>
        </div>
        {#if teams.length}
          <ul class="divide-y divide-line text-sm">
            {#each teams as t (t.id)}
              <li class="flex items-center gap-3 py-2">
                <div class="min-w-0 flex-1">
                  <div class="font-medium">{t.name}</div>
                  <div class="truncate text-xs text-muted">
                    {t.members.length ? t.members.map(nameOf).join(', ') : 'No members yet'}
                  </div>
                </div>
                <button
                  class="btn btn-ghost btn-icon"
                  aria-label="Edit {t.name}"
                  onclick={() => {
                    editingTeam = t;
                    teamFormOpen = true;
                  }}
                >
                  <Icon name="pencil" />
                </button>
                <button
                  class="btn btn-ghost btn-icon text-danger"
                  aria-label="Delete {t.name}"
                  onclick={() => {
                    deletingTeam = t;
                    teamConfirmOpen = true;
                  }}
                >
                  <Icon name="trash" />
                </button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="text-sm text-subtle">
            Working groups for this {series.one_off ? 'meeting' : 'series'}, like “Server Team” or “Security Team”, with people from any side. A task can go to a
            team, and everyone in it gets it in their action items.
          </p>
        {/if}
      </section>

      {#if !series.one_off}
      <section class="card col-span-2">
        <div class="mb-3 flex items-center justify-between">
          <h2 class="card-title"><Icon name="meetings" /> Meetings</h2>
          <button class="btn btn-ghost py-1 text-xs" onclick={() => nav.go({ kind: 'meetings', seriesId })}>
            All meetings <Icon name="arrow" size={13} />
          </button>
        </div>
        {#if meetings.length === 0}
          <EmptyState icon="meetings" title="No meetings yet">
            <button class="btn btn-primary" onclick={() => (addingMeeting = true)}><Icon name="plus" /> Schedule the first one</button>
          </EmptyState>
        {:else}
          <ul class="-mx-2 divide-y divide-line">
            {#each meetings.slice(0, 5) as m (m.id)}
              <li>
                <button class="flex w-full items-center gap-4 rounded-lg px-2 py-2.5 text-left hover:bg-surface-2" onclick={() => nav.go({ kind: 'meeting', meetingId: m.id })}>
                  <span class="w-52 shrink-0 tabular-nums">{formatDateTime(m.scheduled_at)}</span>
                  <span class="min-w-0 flex-1 truncate text-muted">{m.title}</span>
                  <Badge status={m.status} />
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
      {/if}
    </div>
  </div>

  <SeriesForm
    bind:open={editing}
    customerId={series.customer_id}
    {series}
    onsaved={async (s) => {
      series = s;
      await nav.refresh();
      toast.success('Series saved');
    }}
  />
  <SeriesForm
    bind:open={converting}
    customerId={series.customer_id}
    {series}
    convert
    onsaved={async (s) => {
      series = s;
      await nav.refresh();
      toast.success(`${s.name} is now a series`);
    }}
  />
  <PeopleForm
    bind:open={editingPeople}
    {seriesId}
    {contacts}
    {stakeholders}
    {distribution}
    oneOff={series.one_off}
    onsaved={async () => {
      toast.success('People updated');
      await load();
    }}
  />
  <MeetingForm
    bind:open={addingMeeting}
    {series}
    onsaved={async (m) => {
      await nav.refresh();
      nav.go({ kind: 'meeting', meetingId: m.id });
    }}
  />
  <CsvImportDialog bind:open={csvOpen} {seriesId} meetingId={null} customerId={series.customer_id} onimported={load} />
  <TeamForm
    bind:open={teamFormOpen}
    {seriesId}
    {contacts}
    team={editingTeam}
    onsaved={async (t) => {
      toast.success(`${t.name} saved`);
      await load();
    }}
  />
  <ConfirmDialog
    bind:open={teamConfirmOpen}
    title="Delete {deletingTeam?.name}?"
    description="Tasks it owned keep their other owners. The people stay in your contacts."
    confirmLabel="Delete"
    onconfirm={removeTeam}
  />
  <ConfirmDialog
    bind:open={deleting}
    title="Delete {series.name}?"
    description={series.one_off
      ? 'This removes the meeting with its tasks, notes, decisions and minutes. Contacts are kept.'
      : 'This removes the series and all of its meetings. Contacts are kept.'}
    onconfirm={remove}
  />
{/if}
