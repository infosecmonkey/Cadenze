<script lang="ts">
  import { share } from '../chart';
  import type { StatusCounts, TaskStatus } from '../types';
  import { STATUS_STYLE } from './TaskBadge.svelte';

  let { counts }: { counts: StatusCounts } = $props();

  // One stat tile per status, each with a ring meter showing its share of all
  // tasks. Meters use one hue; Delayed takes the reserved "serious" status
  // color, always beside its icon and label.
  const tiles = $derived.by(() => {
    const total = counts.open + counts.in_progress + counts.pending + counts.delayed + counts.closed;
    const rows: { status: TaskStatus; label: string; n: number; alert?: boolean }[] = [
      { status: 'Open', label: 'Open', n: counts.open },
      { status: 'InProgress', label: 'In progress', n: counts.in_progress },
      { status: 'Pending', label: 'Pending', n: counts.pending },
      { status: 'Delayed', label: 'Delayed', n: counts.delayed, alert: true },
      { status: 'Closed', label: 'Closed', n: counts.closed },
    ];
    return rows.map((r) => ({ ...r, fraction: share(r.n, total), total }));
  });

  const R = 22;
  const C = 2 * Math.PI * R;
</script>

<div class="grid grid-cols-5 gap-3" role="list" aria-label="Tasks by status">
  {#each tiles as t (t.status)}
    <div role="listitem" class="card flex items-center gap-3 p-4" aria-label="{t.label}: {t.n} of {t.total} tasks">
      <svg width="56" height="56" viewBox="0 0 56 56" aria-hidden="true" class="shrink-0 -rotate-90">
        <circle cx="28" cy="28" r={R} fill="none" stroke-width="6" style="stroke: var({t.alert ? '--viz-serious-track' : '--viz-track'})" />
        {#if t.fraction > 0}
          <circle
            cx="28"
            cy="28"
            r={R}
            fill="none"
            stroke-width="6"
            stroke-linecap="round"
            stroke-dasharray="{Math.max(t.fraction * C, 0.01)} {C}"
            style="stroke: var({t.alert ? '--viz-serious' : '--viz-1'}); transition: stroke-dasharray 300ms ease"
          />
        {/if}
      </svg>
      <div class="min-w-0">
        <div class="text-2xl leading-none font-semibold">{t.n}</div>
        <div class="mt-1 flex items-center gap-1 text-xs text-muted">
          <span aria-hidden="true" class="text-[10px]">{STATUS_STYLE[t.status].glyph}</span>{t.label}
        </div>
        <div class="text-[11px] text-subtle tabular-nums">{Math.round(t.fraction * 100)}%</div>
      </div>
    </div>
  {/each}
</div>
