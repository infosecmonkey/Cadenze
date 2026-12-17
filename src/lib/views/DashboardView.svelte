<script lang="ts">
  import { onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import StatusTiles from '../components/StatusTiles.svelte';
  import TrendChart from '../components/TrendChart.svelte';
  import { api } from '../api';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import { cadenceLabel, errorMessage, type Dashboard, type MeetingSeries } from '../types';

  let { seriesId }: { seriesId: string } = $props();

  let series = $state<MeetingSeries | null>(null);
  let dash = $state<Dashboard | null>(null);

  onMount(async () => {
    try {
      [series, dash] = await Promise.all([api.getSeries(seriesId), api.getDashboard(seriesId)]);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  });

  const total = $derived(
    dash ? Object.values(dash.counts).reduce((a, b) => a + b, 0) : 0,
  );
</script>

{#if series && dash}
  <div class="page max-w-6xl">
    <PageHeader title="Dashboard">
      {#snippet subtitle()}
        <span>{series?.name}</span>
        <span class="chip">{cadenceLabel(series!.cadence)}</span>
        <span>{total} tasks</span>
      {/snippet}
    </PageHeader>

    {#if total === 0}
      <div class="mb-6">
        <EmptyState icon="dashboard" title="No tasks yet" text="Task gauges fill in as tasks are captured in this series' meetings." />
      </div>
    {:else}
      <section class="mb-6" aria-label="Task status">
        <StatusTiles counts={dash.counts} />
      </section>
    {/if}

    <section class="card mb-6">
      <h2 class="card-title mb-1">Open vs closed</h2>
      <p class="mb-4 text-xs text-muted">Tasks still open (including in progress, pending and delayed) and closed, as of the end of each of the last {dash.trend.length || 'few'} meetings.</p>
      <TrendChart points={dash.trend} />
    </section>

    <section class="card">
      <h2 class="card-title mb-3"><Icon name="meetings" /> Meetings</h2>
      {#if dash.meetings.length === 0}
        <p class="text-sm text-subtle">No meetings yet.</p>
      {:else}
        <table class="w-full text-sm">
          <thead class="border-b border-line text-left text-xs text-subtle">
            <tr>
              <th class="py-2 font-medium">When</th>
              <th class="py-2 font-medium">Title</th>
              <th class="py-2 font-medium">Status</th>
              <th class="py-2 font-medium">Attendance</th>
              <th class="py-2 font-medium">Minutes</th>
              <th class="py-2"><span class="sr-only">Open</span></th>
            </tr>
          </thead>
          <tbody class="divide-y divide-line">
            {#each dash.meetings as m (m.id)}
              <tr>
                <td class="py-2.5 pr-3 whitespace-nowrap">{formatDateTime(m.scheduled_at)}</td>
                <td class="py-2.5 pr-3 text-muted">{m.title}</td>
                <td class="py-2.5 pr-3"><Badge status={m.status} /></td>
                <td class="py-2.5 pr-3 tabular-nums">{m.roll_call ? `${m.present} of ${m.roll_call}` : '—'}</td>
                <td class="py-2.5 pr-3">
                  {#if m.report_version === null}
                    <span class="text-subtle">Not generated</span>
                  {:else if m.report_recipients > 0}
                    <span class="inline-flex items-center gap-1 text-success"><Icon name="check" size={13} />v{m.report_version} sent to {m.report_recipients}</span>
                  {:else}
                    <span class="text-muted">v{m.report_version} generated, not sent</span>
                  {/if}
                </td>
                <td class="py-2 text-right whitespace-nowrap">
                  <button class="btn btn-ghost py-1 text-xs" onclick={() => nav.go({ kind: 'report', meetingId: m.id })}>Minutes</button>
                  <button class="btn btn-ghost py-1 text-xs" onclick={() => nav.go({ kind: 'meeting', meetingId: m.id })}>Open <Icon name="arrow" size={13} /></button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </section>
  </div>
{/if}
