<script lang="ts">
  import type { Minutes } from '../types';

  // The same content and order as the PDF (src-tauri/src/report/minutes.typ).
  let { m }: { m: Minutes } = $props();

  const counts = $derived([
    ['Open', m.snapshot.open],
    ['In progress', m.snapshot.in_progress],
    ['Pending', m.snapshot.pending],
    ['Delayed', m.snapshot.delayed],
    ['Closed', m.snapshot.closed],
  ] as const);
</script>

{#snippet heading(text: string)}
  <h3 class="mt-6 mb-2 border-b border-line pb-1 text-[11px] font-bold tracking-wider text-accent uppercase">{text}</h3>
{/snippet}
{#snippet none()}<p class="text-sm text-subtle">None recorded.</p>{/snippet}

<article class="text-sm leading-relaxed" aria-label="Minutes preview">
  <p class="text-xs tracking-wide text-muted uppercase">{m.customer} · {m.series}</p>
  <h2 class="mt-1 text-xl font-bold">{m.title}</h2>
  <p>{m.date}</p>
  {#if m.start}<p class="text-muted">{m.start}{m.end ? ` – ${m.end}` : ''}{m.duration ? ` (${m.duration})` : ''}</p>{/if}
  {#if m.owner}<p class="text-muted">Owner: {m.owner}</p>{/if}

  {@render heading('Attendees')}
  {#if m.attendees.length === 0}{@render none()}{/if}
  {#each m.attendees as g (g.team)}
    <p class="mt-1 text-[11px] font-bold text-muted uppercase">{g.team}</p>
    <p>{#each g.people as p, i (p.name + i)}{i ? '; ' : ''}{p.name}{#if p.title}, <span class="text-muted">{p.title}</span>{/if}{#if p.joined}<span class="text-muted">&nbsp;({p.joined})</span>{/if}{/each}</p>
  {/each}
  {#if m.absent.length}
    <p class="mt-1 text-[11px] font-bold text-muted uppercase">Absent</p>
    <p>{m.absent.map((p) => `${p.name} (${p.team})`).join('; ')}</p>
  {/if}

  {#if m.summary}
    {@render heading(m.summary.ai ? 'Summary (AI-generated)' : 'Summary')}
    <div class="space-y-1 rounded-lg bg-surface-2 p-3">
      {#each m.summary.blocks as b, i (i)}
        {#if b.kind === 'heading'}
          <p class="pt-1 font-semibold first:pt-0">{b.text}</p>
        {:else if b.kind === 'bullet'}
          <p class="flex gap-2"><span aria-hidden="true">•</span><span>{b.text}</span></p>
        {:else}
          <p>{b.text}</p>
        {/if}
      {/each}
    </div>
  {/if}

  {@render heading('Decisions')}
  {#if m.decisions.length === 0}{@render none()}{/if}
  {#each m.decisions as d, i (i)}
    <div class="mb-2">
      <p class="font-semibold">{i + 1}. {d.title}</p>
      {#if d.body}<p class="whitespace-pre-wrap">{d.body}</p>{/if}
      {#if d.decided_by.length || d.tasks.length}
        <p class="text-xs text-muted">{[d.decided_by.length ? `Decided by ${d.decided_by.join(', ')}` : '', d.tasks.length ? `Tasks: ${d.tasks.join(', ')}` : ''].filter(Boolean).join(' · ')}</p>
      {/if}
    </div>
  {/each}

  {@render heading('New tasks')}
  {#if m.new_tasks.length === 0}{@render none()}{/if}
  {#each m.new_tasks as t (t.key)}
    <div class="mb-2">
      <p><span class="font-mono text-xs text-muted">{t.key}</span> <span class="font-semibold">{t.title}</span></p>
      <p class="text-xs text-muted">
        {[t.primary ? `Owner: ${t.primary}` : t.teams?.length ? '' : 'Unassigned', t.secondary.length ? `Also: ${t.secondary.join(', ')}` : '', t.teams?.length ? `${t.teams.length === 1 ? 'Team' : 'Teams'}: ${t.teams.join(', ')}` : '', `Severity ${t.severity}`, `Criticality ${t.criticality}`, t.due ? `Due ${t.due}` : '', t.status].filter(Boolean).join(' · ')}
      </p>
    </div>
  {/each}

  {@render heading('Updated tasks')}
  {#if m.updated_tasks.length === 0}{@render none()}{/if}
  {#each m.updated_tasks as t (t.key)}
    <div class="mb-2">
      <p class="flex justify-between gap-3">
        <span><span class="font-mono text-xs text-muted">{t.key}</span> <span class="font-semibold">{t.title}</span></span>
        <span class="text-xs whitespace-nowrap text-muted">{t.status} · {t.percent}%</span>
      </p>
      {#each t.updates as u, i (i)}
        <div class="mt-1 ml-1 border-l-2 border-line pl-3">
          <p class="text-xs text-muted">{u.time}{u.percent !== null ? ` · ${u.percent}%` : ''}</p>
          {#if u.body}<p class="whitespace-pre-wrap">{u.body}</p>{/if}
        </div>
      {/each}
    </div>
  {/each}

  {@render heading('Notes')}
  {#if m.notes.length === 0}{@render none()}{/if}
  {#each m.notes as n, i (i)}
    <p class="mb-2 border-l-2 border-line pl-3 whitespace-pre-wrap">{n}</p>
  {/each}

  {@render heading('Open items snapshot')}
  <div class="grid grid-cols-5 gap-2">
    {#each counts as [label, n] (label)}
      <div class="rounded-lg border border-line py-2 text-center">
        <div class="text-lg font-bold">{n}</div>
        <div class="text-[11px] text-muted">{label}</div>
      </div>
    {/each}
  </div>
</article>
