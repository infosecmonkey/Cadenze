<script lang="ts">
  import { nearestIndex, niceMax, ticks, xAt } from '../chart';
  import { isoDate } from '../format';
  import type { TrendPoint } from '../types';

  let { points }: { points: TrendPoint[] } = $props();

  // Two series on one axis: Open (slot 1) and Closed (slot 2). Legend above,
  // direct labels at the line ends, crosshair + tooltip on hover or arrow keys,
  // and a table view for exact values.
  const SERIES = [
    { key: 'open', label: 'Open', color: 'var(--viz-1)' },
    { key: 'closed', label: 'Closed', color: 'var(--viz-2)' },
  ] as const;

  const H = 200;
  const PAD_X = 16;
  const PAD_TOP = 12;
  const PAD_BOTTOM = 26;
  const LABEL_W = 78;

  let width = $state(640);
  let active = $state<number | null>(null);
  let showTable = $state(false);

  const plotW = $derived(Math.max(width - LABEL_W, 120));
  const top = $derived(niceMax(Math.max(0, ...points.flatMap((p) => [p.open, p.closed]))));
  const y = (v: number) => PAD_TOP + (1 - v / top) * (H - PAD_TOP - PAD_BOTTOM);
  const x = (i: number) => xAt(i, points.length, plotW, PAD_X);
  const path = (key: 'open' | 'closed') =>
    points.map((p, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)},${y(p[key]).toFixed(1)}`).join('');
  const last = $derived(points[points.length - 1]);
  // Keep end labels from colliding when the two values are close.
  const endLabels = $derived.by(() => {
    if (!last) return [];
    const a = { ...SERIES[0], v: last.open, y: y(last.open) };
    const b = { ...SERIES[1], v: last.closed, y: y(last.closed) };
    if (Math.abs(a.y - b.y) < 14) {
      const mid = (a.y + b.y) / 2;
      const upper = a.v >= b.v ? a : b;
      const lower = upper === a ? b : a;
      upper.y = mid - 7;
      lower.y = mid + 7;
    }
    return [a, b];
  });

  function onmove(e: PointerEvent) {
    const rect = (e.currentTarget as SVGElement).getBoundingClientRect();
    active = nearestIndex(e.clientX - rect.left, points.length, plotW, PAD_X);
  }

  function onkeydown(e: KeyboardEvent) {
    if (!points.length) return;
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      const i = active ?? points.length - 1;
      active = Math.max(0, Math.min(points.length - 1, i + (e.key === 'ArrowRight' ? 1 : -1)));
    } else if (e.key === 'Escape') {
      active = null;
    }
  }

  const point = $derived(active !== null ? points[active] : undefined);
</script>

<div class="mb-3 flex items-center gap-4 text-xs text-muted">
  {#each SERIES as s (s.key)}
    <span class="inline-flex items-center gap-1.5">
      <span class="h-0.5 w-4 rounded" style="background: {s.color}" aria-hidden="true"></span>{s.label}
    </span>
  {/each}
  <button class="ml-auto text-xs text-muted hover:text-fg" aria-pressed={showTable} onclick={() => (showTable = !showTable)}>
    {showTable ? 'Show chart' : 'Show table'}
  </button>
</div>

{#if points.length === 0}
  <p class="py-8 text-center text-sm text-subtle">The trend starts once a meeting in this series has taken place.</p>
{:else if showTable}
  <table class="w-full text-sm">
    <thead class="text-left text-xs text-subtle">
      <tr><th class="py-1.5 font-medium">Meeting</th><th class="py-1.5 text-right font-medium">Open</th><th class="py-1.5 text-right font-medium">Closed</th></tr>
    </thead>
    <tbody class="divide-y divide-line">
      {#each points as p (p.meeting_id)}
        <tr><td class="py-1.5">{isoDate(p.scheduled_at)}</td><td class="py-1.5 text-right tabular-nums">{p.open}</td><td class="py-1.5 text-right tabular-nums">{p.closed}</td></tr>
      {/each}
    </tbody>
  </table>
{:else}
  <div class="relative" bind:clientWidth={width}>
    <!-- Keyboard: focus the chart, then ← / → move the crosshair, Esc clears it.
         It is a real arrow-key widget (role=application), which Svelte's
         checker does not count as interactive. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <svg
      width={width}
      height={H}
      role="application"
      aria-roledescription="chart"
      aria-label="Open and closed tasks at each of the last {points.length} meetings. Use the arrow keys to read values, or Show table."
      tabindex="0"
      class="block overflow-visible outline-none focus-visible:ring-2 focus-visible:ring-ring"
      onpointermove={onmove}
      onpointerleave={() => (active = null)}
      {onkeydown}
      onblur={() => (active = null)}
    >
      {#each ticks(top) as t (t)}
        <line x1={PAD_X} x2={plotW - PAD_X} y1={y(t)} y2={y(t)} style="stroke: var(--viz-grid)" stroke-width="1" />
        <text x={0} y={y(t) + 3.5} font-size="10" class="fill-subtle">{t}</text>
      {/each}
      {#each points as p, i (p.meeting_id)}
        {#if i === 0 || i === points.length - 1 || points.length <= 6}
          <text x={x(i)} y={H - 6} font-size="10" text-anchor="middle" class="fill-subtle">{isoDate(p.scheduled_at).slice(5)}</text>
        {/if}
      {/each}
      {#if active !== null}
        <line x1={x(active)} x2={x(active)} y1={PAD_TOP} y2={H - PAD_BOTTOM} class="stroke-subtle" stroke-width="1" />
      {/if}
      {#each SERIES as s (s.key)}
        <path d={path(s.key)} fill="none" stroke={s.color} stroke-width="2" stroke-linejoin="round" stroke-linecap="round" />
        {#each points as p, i (p.meeting_id)}
          {#if i === points.length - 1 || i === active}
            <circle cx={x(i)} cy={y(p[s.key])} r="4" fill={s.color} style="stroke: var(--surface)" stroke-width="2" />
          {/if}
        {/each}
      {/each}
      {#each endLabels as l (l.key)}
        <text x={plotW - PAD_X + 10} y={l.y + 4} font-size="11" class="fill-fg font-medium">{l.label} {l.v}</text>
      {/each}
    </svg>
    {#if point && active !== null}
      <div
        class="pointer-events-none absolute top-0 z-10 rounded-lg border border-line bg-surface px-3 py-2 text-xs shadow-lg"
        style="left: {Math.min(x(active) + 12, width - 150)}px"
        role="status"
      >
        <div class="mb-1 text-subtle">{isoDate(point.scheduled_at)}</div>
        {#each SERIES as s (s.key)}
          <div class="flex items-center gap-2">
            <span class="size-2 rounded-full" style="background: {s.color}" aria-hidden="true"></span>
            <span class="font-semibold text-fg tabular-nums">{point[s.key]}</span>
            <span class="text-muted">{s.label}</span>
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}
