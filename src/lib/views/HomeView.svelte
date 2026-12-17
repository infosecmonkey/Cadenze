<script lang="ts">
  import Badge from '../components/Badge.svelte';
  import Icon from '../components/Icon.svelte';
  import Welcome from '../components/Welcome.svelte';
  import { formatDateTime } from '../format';
  import { nav } from '../state.svelte';

  interface Props {
    onnewcustomer: () => void;
  }
  let { onnewcustomer }: Props = $props();

  const stats = $derived({
    customers: nav.customers.length,
    series: nav.customers.reduce((n, c) => n + c.series.filter((s) => !s.one_off).length, 0),
    meetings: nav.customers.reduce((n, c) => n + c.series.reduce((m, s) => m + s.meetings.length, 0), 0),
  });

  const upcoming = $derived.by(() => {
    const now = new Date().toISOString();
    return nav.customers
      .flatMap((c) =>
        c.series.flatMap((s) => s.meetings.map((m) => ({ ...m, customer: c.name, series: s.one_off ? 'One-off' : s.name }))),
      )
      .filter((m) => m.scheduled_at >= now)
      .sort((a, b) => a.scheduled_at.localeCompare(b.scheduled_at))
      .slice(0, 6);
  });
</script>

<div class="page">
  {#if !(nav.loaded && stats.customers === 0)}
    <header class="mb-8">
      <h1 class="page-title">Welcome back</h1>
      <p class="mt-1.5 text-muted">Your customers, series and meetings at a glance.</p>
    </header>
  {/if}

  {#if nav.loaded && stats.customers === 0}
    <Welcome {onnewcustomer} />
  {:else}
    <div class="mb-8 grid grid-cols-3 gap-4">
      {#each [{ label: 'Customers', value: stats.customers, icon: 'customer' }, { label: 'Series', value: stats.series, icon: 'series' }, { label: 'Meetings', value: stats.meetings, icon: 'meetings' }] as const as s (s.label)}
        <div class="card flex items-center gap-4">
          <div class="rounded-xl bg-accent-soft p-2.5 text-accent"><Icon name={s.icon} size={20} /></div>
          <div>
            <div class="text-2xl font-semibold tabular-nums">{s.value}</div>
            <div class="text-xs text-muted">{s.label}</div>
          </div>
        </div>
      {/each}
    </div>

    <section class="card">
      <h2 class="card-title mb-4"><Icon name="clock" /> Upcoming meetings</h2>
      {#if upcoming.length === 0}
        <p class="text-sm text-muted">Nothing scheduled. Open a series and add a meeting.</p>
      {:else}
        <ul class="-mx-2 divide-y divide-line">
          {#each upcoming as m (m.id)}
            <li>
              <button
                class="flex w-full items-center gap-4 rounded-lg px-2 py-2.5 text-left hover:bg-surface-2"
                onclick={() => nav.go({ kind: 'meeting', meetingId: m.id })}
              >
                <span class="w-48 shrink-0 text-sm tabular-nums">{formatDateTime(m.scheduled_at)}</span>
                <span class="min-w-0 flex-1 truncate">
                  <span class="font-medium">{m.title}</span>
                  <span class="text-muted"> · {m.customer}</span>
                </span>
                <Badge status={m.status} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
</div>
