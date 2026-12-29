<script lang="ts">
  import LinkedText from './LinkedText.svelte';
  import { tick } from 'svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import TaskBadge from '../components/TaskBadge.svelte';
  import { formatDateTime, formatDue } from '../format';
  import type { FeedItem } from '../feed';
  import { taskStatusLabel, type TaskView } from '../types';
  import DecisionEditor from './DecisionEditor.svelte';
  import NoteEditor from './NoteEditor.svelte';
  import type { WorkspaceState } from './state.svelte';
  import TaskEditor from './TaskEditor.svelte';

  let { w }: { w: WorkspaceState } = $props();

  let list: HTMLElement | undefined = $state();

  // Keep the selected row in view as J / K move through the feed.
  $effect(() => {
    const key = w.selectedKey;
    if (!key || !list) return;
    void tick().then(() =>
      list?.querySelector(`[data-key="${CSS.escape(key)}"]`)?.scrollIntoView({ block: 'nearest' }),
    );
  });

  function onkeydown(e: KeyboardEvent) {
    // Only keys aimed at the list itself; typing in an inline editor passes through.
    if (e.target !== e.currentTarget) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      w.move(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      w.move(-1);
    } else if (e.key === 'ArrowRight' && w.selectedKey) {
      e.preventDefault();
      w.setExpanded(w.selectedKey, true);
    } else if (e.key === 'ArrowLeft' && w.selectedKey) {
      e.preventDefault();
      w.setExpanded(w.selectedKey, false);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      w.openSelected();
    }
  }

  function primaryOwner(t: TaskView) {
    const p = t.assignees.find((x) => x.is_primary);
    if (!p) return null;
    const n = t.assignees.length;
    return n > 1 ? `${w.contactName(p.contact_id)} +${n - 1}` : w.contactName(p.contact_id);
  }

  const taskKey = (id: string) => w.ws!.tasks.find((t) => t.id === id)?.task_key ?? '';
  const decisionsFor = (taskId: string) => w.ws!.decisions.filter((d) => d.task_ids.includes(taskId));
  const label = (item: FeedItem) =>
    item.kind === 'task' ? item.task.task_key : item.kind === 'note' ? 'note' : 'decision';
</script>

<!-- A child entry under an expanded item: indented, on a guide line. -->
{#snippet entry(meta: string, body: string, chips: string[] = [], accent = false)}
  <li class="relative pl-5">
    <span class="absolute top-[0.45rem] -left-[0.3rem] size-2 rounded-full ring-2 ring-surface {accent ? 'bg-accent' : 'bg-subtle'}" aria-hidden="true"></span>
    <div class="flex flex-wrap items-center gap-1.5 text-xs text-subtle">
      <span>{meta}</span>
      {#each chips as c (c)}<span class="chip">{c}</span>{/each}
    </div>
    {#if body}<p class="mt-0.5 text-sm whitespace-pre-wrap"><LinkedText text={body} onkey={(k) => void w.openTaskKey(k)} /></p>{/if}
  </li>
{/snippet}

{#snippet section(title: string)}
  <h4 class="mb-2 -ml-px text-[11px] font-semibold tracking-wider text-subtle uppercase">{title}</h4>
{/snippet}

{#if w.items.length === 0}
  <div class="px-8 py-10">
    <EmptyState icon="meeting" title="Nothing captured yet" text="Press T for a task, N for a note or D for a decision. Open tasks from earlier meetings show up here automatically." />
  </div>
{:else if w.visible.length === 0}
  <p class="px-8 py-10 text-center text-sm text-muted">No items match the filters.</p>
{:else}
  <div
    bind:this={list}
    role="listbox"
    tabindex="0"
    aria-label="Meeting feed"
    aria-activedescendant={w.selectedKey ? `feed-${w.selectedKey}` : undefined}
    class="space-y-2 px-8 py-5 outline-none"
    {onkeydown}
  >
    {#each w.visible as item (item.key)}
      {@const sel = item.key === w.selectedKey}
      {@const editing = w.editing !== null && `${w.editing.kind}:${w.editing.id}` === item.key}
      {@const open = w.expanded.has(item.key) && !editing}
      <!-- Keys are handled by the listbox (aria-activedescendant); a click
           focuses the listbox because rows are not focusable themselves. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
      <div
        id="feed-{item.key}"
        data-key={item.key}
        role="option"
        aria-selected={sel}
        class="cursor-default rounded-xl border bg-surface px-3 py-3 transition-colors {sel ? 'border-accent shadow-sm ring-2 ring-accent/20' : 'border-line hover:border-subtle/50'}"
        onclick={() => (w.selectedKey = item.key)}
        ondblclick={() => {
          w.selectedKey = item.key;
          w.openSelected();
        }}
      >
        <div class="flex items-start gap-2">
          <!-- Mouse affordance; keyboard users press E or → / ←. -->
          <button
            tabindex="-1"
            class="-my-0.5 rounded p-0.5 text-subtle hover:bg-surface-2 hover:text-fg"
            aria-expanded={open}
            aria-label="{open ? 'Collapse' : 'Expand'} {label(item)}"
            onclick={(e) => {
              e.stopPropagation();
              w.selectedKey = item.key;
              w.toggleExpanded(item.key);
            }}
          >
            <Icon name="chevron" size={15} class="transition-transform duration-150 {open ? 'rotate-90' : ''}" />
          </button>
          <TaskBadge kind={item.kind} />
          <div class="min-w-0 flex-1">
            {#if item.kind === 'task'}
              {@const t = item.task}
              <div class="flex items-baseline gap-2">
                <span class="font-mono text-xs text-subtle">{t.task_key}</span>
                <span class="font-medium {open ? '' : 'truncate'} {t.effective_status === 'Closed' ? 'text-muted line-through decoration-subtle' : ''}">{t.title}</span>
              </div>
              <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted">
                <TaskBadge status={t.effective_status} />
                {#if t.severity !== 'Medium'}<TaskBadge level={t.severity} prefix="Sev" />{/if}
                {#if t.criticality !== 'Medium'}<TaskBadge level={t.criticality} prefix="Crit" />{/if}
                {#if primaryOwner(t)}<span>★ {primaryOwner(t)}</span>{:else if !t.teams?.length}<span class="text-subtle">Unassigned</span>{/if}
                {#each t.teams ?? [] as id (id)}<span class="chip">{w.teamName(id)}</span>{/each}
                {#if t.due_date}<span class={t.effective_status === 'Delayed' ? 'font-medium text-orange-700 dark:text-orange-300' : ''}>Due {formatDue(t.due_date, t.due_time)}</span>{/if}
                {#if item.carriedOver}<span class="chip">Carried over</span>{/if}
                {#if t.merged_into_key}<span class="chip">Merged into {t.merged_into_key}</span>{/if}
                {#if t.merged_count}<span class="chip">{t.merged_count} merged in</span>{/if}
                {#if item.updatedHere}<span class="chip">Updated</span>{/if}
                {#if !open && t.updates.length}<span class="text-subtle">{t.updates.length} update{t.updates.length === 1 ? '' : 's'}</span>{/if}
                {#if (t.steps ?? []).some((s) => !s.done && !s.converted_task_id)}
                  {@const n = t.steps.filter((s) => !s.done && !s.converted_task_id).length}
                  <span class="text-subtle">{n} next step{n === 1 ? '' : 's'}</span>
                {/if}
              </div>
            {:else if item.kind === 'note'}
              <p class="text-sm whitespace-pre-wrap {open ? '' : 'line-clamp-2'}"><LinkedText text={item.note.body} onkey={(k) => void w.openTaskKey(k)} /></p>
            {:else}
              {@const d = item.decision}
              <div class="font-medium">{d.title}</div>
              {#if d.body && !open}<p class="mt-0.5 line-clamp-1 text-sm text-muted"><LinkedText text={d.body} onkey={(k) => void w.openTaskKey(k)} /></p>{/if}
              {#if !open && (d.task_ids.length || d.decided_by.length)}
                <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted">
                  {#each d.task_ids as id (id)}<span class="chip font-mono">{taskKey(id)}</span>{/each}
                  {#if d.decided_by.length}<span>Decided by {d.decided_by.map((id) => w.contactName(id)).join(', ')}</span>{/if}
                </div>
              {/if}
            {/if}
            {#if open}
              <!-- Everything under the item is indented on a guide line so it reads as belonging to it. -->
              <div class="mt-3 space-y-4 border-l-2 border-line pb-1 pl-5" data-testid="expanded-{item.key}">
                {#if item.kind === 'task'}
                  {@const t = item.task}
                  <div>
                    {@render section('Description')}
                    <p class="text-sm whitespace-pre-wrap {t.description ? '' : 'text-subtle'}">{#if t.description}<LinkedText text={t.description} onkey={(k) => void w.openTaskKey(k)} />{:else}No description.{/if}</p>
                  </div>

                  <div class="grid grid-cols-2 gap-x-8 gap-y-1 text-sm sm:grid-cols-4">
                    <div><span class="text-xs text-subtle">Owners</span><div>
                      {#each t.assignees as a (a.id)}<div>{a.is_primary ? '★ ' : ''}{w.contactName(a.contact_id)}{#if a.is_primary}<span class="sr-only"> (primary)</span>{/if}</div>{:else}<span class="text-subtle">Unassigned</span>{/each}
                    </div></div>
                    <div><span class="text-xs text-subtle">Status</span><div>{taskStatusLabel(t.effective_status)}{t.effective_status !== t.status ? ` (set: ${taskStatusLabel(t.status)})` : ''}</div></div>
                    <div><span class="text-xs text-subtle">Severity / criticality</span><div>{t.severity} / {t.criticality}</div></div>
                    <div><span class="text-xs text-subtle">Due</span><div>{t.due_date ? formatDue(t.due_date, t.due_time) : '—'}</div></div>
                  </div>

                  <div>
                    {@render section(`Updates (${t.updates.length})`)}
                    {#if t.updates.length === 0}
                      <p class="text-sm text-subtle">No updates yet. Select the task and press U.</p>
                    {:else}
                      <ol class="space-y-3 border-l border-line">
                        {#each [...t.updates].reverse() as u (u.id)}
                          {@const here = u.meeting_id === w.ws!.meeting.id}
                          {@render entry(
                            formatDateTime(u.created_at),
                            u.body,
                            [...(u.percent_complete !== null ? [`${u.percent_complete}%`] : []), ...(here ? ['This meeting'] : [])],
                            here,
                          )}
                        {/each}
                      </ol>
                    {/if}
                  </div>

                  {#if decisionsFor(t.id).length}
                    <div>
                      {@render section('Decisions')}
                      <ol class="space-y-3 border-l border-line">
                        {#each decisionsFor(t.id) as d (d.id)}
                          {@render entry(formatDateTime(d.created_at), d.title)}
                        {/each}
                      </ol>
                    </div>
                  {/if}
                {:else if item.kind === 'note'}
                  <p class="text-xs text-subtle">Added {formatDateTime(item.note.created_at)}</p>
                {:else}
                  {@const d = item.decision}
                  <div>
                    {@render section('Details')}
                    <p class="text-sm whitespace-pre-wrap {d.body ? '' : 'text-subtle'}">{#if d.body}<LinkedText text={d.body} onkey={(k) => void w.openTaskKey(k)} />{:else}No details.{/if}</p>
                  </div>
                  <div>
                    {@render section('Decided by')}
                    <p class="text-sm">{d.decided_by.length ? d.decided_by.map((id) => w.contactName(id)).join(', ') : '—'}</p>
                  </div>
                  {#if d.task_ids.length}
                    <div>
                      {@render section('Tagged tasks')}
                      <ol class="space-y-2 border-l border-line">
                        {#each d.task_ids as id (id)}
                          {@const tk = w.task(id)}
                          {@render entry(taskKey(id), tk?.title ?? '', tk ? [taskStatusLabel(tk.effective_status)] : [])}
                        {/each}
                      </ol>
                    </div>
                  {/if}
                {/if}
                <button
                  tabindex="-1"
                  class="btn btn-ghost -ml-2 py-1 text-xs"
                  onclick={(e) => {
                    e.stopPropagation();
                    w.selectedKey = item.key;
                    w.openSelected();
                  }}
                >
                  <Icon name="pencil" size={13} /> Edit <span class="kbd">Enter</span>
                </button>
              </div>
            {/if}
          </div>
          {#if item.kind === 'task'}
            <div class="flex w-20 shrink-0 flex-col items-end gap-1 pt-0.5" aria-label="{item.task.percent_complete}% complete">
              <span class="text-xs text-muted tabular-nums">{item.task.percent_complete}%</span>
              <span class="h-1.5 w-full overflow-hidden rounded-full bg-surface-2">
                <span class="block h-full rounded-full bg-accent transition-[width]" style="width: {item.task.percent_complete}%"></span>
              </span>
            </div>
          {/if}
        </div>
        {#if editing}
          <!-- The editor opens under the item, full width, indented past the chevron. -->
          <div class="ml-7">
            {#if item.kind === 'task'}
              {#key item.task.id}<TaskEditor {w} task={item.task} />{/key}
            {:else if item.kind === 'note'}
              {#key item.note.id}<NoteEditor {w} note={item.note} />{/key}
            {:else}
              {#key item.decision.id}<DecisionEditor {w} decision={item.decision} />{/key}
            {/if}
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/if}
