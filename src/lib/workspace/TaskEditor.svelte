<script lang="ts">
  import { company, sideLabel } from '../company.svelte';
  import { onDestroy, tick, untrack } from 'svelte';
  import MultiPicker from '../components/MultiPicker.svelte';
  import { api } from '../api';
  import { Autosave } from '../autosave.svelte';
  import { formatDateTime } from '../format';
  import { help } from '../help.svelte';
  import { toast } from '../state.svelte';
  import { errorMessage, LEVELS, TASK_STATUSES, taskInput, type MergedItem, type TaskInput, type TaskView } from '../types';
  import InlineEditor from './InlineEditor.svelte';
  import LinkedText from './LinkedText.svelte';
  import StepList from './StepList.svelte';
  import type { WorkspaceState } from './state.svelte';

  interface Props {
    w: WorkspaceState;
    task: TaskView;
  }
  let { w, task }: Props = $props();

  const save = new Autosave();
  // A local draft so saves coming back never clobber what is being typed.
  // The editor is keyed by task id, so this runs once per task.
  // svelte-ignore state_referenced_locally
  let draft = $state<TaskInput>(taskInput(task));
  let updateBody = $state('');
  let updatePct = $state('');

  const meetingId = $derived(w.ws!.meeting.id);
  const people = $derived([
    ...w.liveContacts.map((c) => ({
      id: c.id,
      label: c.full_name,
      sublabel: `${c.customer_id === null ? 'Shared · ' : ''}${sideLabel(c.team)} · ${c.organization}`,
    })),
    // Teams own tasks too; their members get them in action items.
    ...(w.ws?.teams ?? []).map((t) => ({
      id: `team:${t.id}`,
      label: t.name,
      sublabel: `Team · ${t.members.length} ${t.members.length === 1 ? 'person' : 'people'}`,
    })),
  ]);
  const assigneeIds = $derived([
    ...[...task.assignees].sort((a, b) => Number(b.is_primary) - Number(a.is_primary)).map((a) => a.contact_id),
    ...(task.teams ?? []).map((id) => `team:${id}`),
  ]);
  const updates = $derived([...task.updates].reverse());

  // As the card was when opened, for Undo after leaving it.
  const decisionIds = (id: string) => w.ws!.decisions.filter((d) => d.task_ids.includes(id)).map((d) => d.id);
  const ownerIds = (t: TaskView) => [
    ...[...t.assignees].sort((a, b) => Number(b.is_primary) - Number(a.is_primary)).map((a) => a.contact_id),
    ...(t.teams ?? []).map((id) => `team:${id}`),
  ];
  const opened = untrack(() => ({ input: taskInput(task), owners: ownerIds(task), decisions: decisionIds(task.id) }));
  const sameAsOpened = (t: TaskView) =>
    JSON.stringify([taskInput(t), ownerIds(t), decisionIds(t.id)]) ===
    JSON.stringify([opened.input, opened.owners, opened.decisions]);

  // However the card is left (Done, Esc, another card), save it and offer Undo.
  onDestroy(() => {
    const id = task.id;
    const key = task.task_key;
    void save.flush().then(() => {
      const now = w.task(id);
      if (!now || sameAsOpened(now)) return;
      toast.success(`Saved ${key}`, {
        label: 'Undo',
        run: () =>
          void (async () => {
            try {
              await api.updateTask(id, opened.input);
              await w.setTaskDecisions(id, opened.decisions);
              // Setting the owners returns the task as it now stands.
              const persons = opened.owners.filter((o) => !o.startsWith('team:'));
              const teams = opened.owners.filter((o) => o.startsWith('team:')).map((o) => o.slice(5));
              w.patchTask(await api.setTaskAssignees(id, { primary: persons[0] ?? null, secondaries: persons.slice(1), teams }));
              toast.success(`${key} is back as it was`);
            } catch (e) {
              toast.error(errorMessage(e));
            }
          })(),
      });
    });
  });

  // Correcting an update, e.g. a % complete missed when it was given.
  let editingUpdate = $state<string | null>(null);
  let editBody = $state('');
  let editPct = $state('');
  let editField: HTMLTextAreaElement | undefined = $state();

  async function startEdit(u: { id: string; body: string; percent_complete: number | null }) {
    editingUpdate = u.id;
    editBody = u.body;
    editPct = u.percent_complete === null ? '' : String(u.percent_complete);
    await tick();
    editField?.focus();
  }

  async function saveEdit() {
    if (!editingUpdate) return;
    const pct = editPct.trim() === '' ? null : Number(editPct);
    if (pct !== null && (!Number.isInteger(pct) || pct < 0 || pct > 100)) {
      return toast.error('Percent complete must be a whole number from 0 to 100');
    }
    try {
      w.patchTask(await api.editTaskUpdate(editingUpdate, editBody, pct));
      editingUpdate = null;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  // Esc cancels the correction only, not the whole task editor.
  function editKeys(e: KeyboardEvent, multiline: boolean) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      editingUpdate = null;
    } else if (e.key === 'Enter' && (!multiline || e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      e.stopPropagation();
      void saveEdit();
    }
  }
  const decisions = $derived(w.ws!.decisions.map((d) => ({ id: d.id, label: d.title })));
  const linkedDecisions = $derived(w.ws!.decisions.filter((d) => d.task_ids.includes(task.id)).map((d) => d.id));

  function persist() {
    const input = $state.snapshot(draft);
    return api.updateTask(task.id, input).then((v) => w.patchTask(v));
  }
  const edit = () => save.schedule(persist);
  const editNow = () => save.now(persist);

  // People in order (the first is primary); teams own it alongside them.
  function setAssignees(ids: string[]) {
    const persons = ids.filter((id) => !id.startsWith('team:'));
    const teams = ids.filter((id) => id.startsWith('team:')).map((id) => id.slice(5));
    void save.now(() =>
      api
        .setTaskAssignees(task.id, { primary: persons[0] ?? null, secondaries: persons.slice(1), teams })
        .then((v) => w.patchTask(v)),
    );
  }

  async function addUpdate() {
    const pct = updatePct.trim() === '' ? null : Number(updatePct);
    if (pct !== null && (!Number.isInteger(pct) || pct < 0 || pct > 100)) return;
    if (!updateBody.trim() && pct === null) return;
    if (await w.addUpdate(task.id, updateBody, pct)) {
      updateBody = '';
      updatePct = '';
    }
  }

  function onUpdateKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void addUpdate();
    }
  }

  async function close() {
    await save.flush();
    w.closeEditor();
  }

  // History: what was merged into this task, each entry sendable to the main card.
  let tab = $state<'details' | 'history'>('details');
  let history = $state<MergedItem[] | null>(null);
  async function showHistory() {
    tab = 'history';
    try {
      history = await api.taskHistory(task.id);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  async function sendToMain(entryId: string) {
    try {
      w.patchTask(await api.sendHistoryToTask(task.id, entryId));
      history = await api.taskHistory(task.id);
      toast.success(`Added to ${task.task_key}'s updates`);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  function tabKeys(e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      if (tab === 'details') void showHistory();
      else tab = 'details';
      void tick().then(() => document.getElementById(`te-tab-${tab}-${task.id}`)?.focus());
    }
  }

  // Help, while a task is open, starts at tasks.
  help.context = { page: 'tasks-notes-decisions', heading: 'Tasks' };
  onDestroy(() => (help.context = null));
</script>

<InlineEditor kind="task" heading={task.task_key} saveState={save.state} onclose={close} ondelete={() => w.deleteTask(task.id)}>
  <div class="grid gap-x-8 gap-y-5 lg:grid-cols-[minmax(0,1fr)_20rem]">
    <!-- Left: the words. -->
    <div class="space-y-4">
      {#if task.merged_into_key}
        <p class="rounded-xl border border-line bg-surface-2 px-3 py-2 text-sm">
          Merged into <LinkedText text={task.merged_into_key} onkey={(k) => void w.openTaskKey(k)} />; carry on there.
        </p>
      {/if}
      {#if task.merged_count > 0}
        <div class="flex gap-1 border-b border-line" role="tablist" aria-label="{task.task_key} views">
          <button
            id="te-tab-details-{task.id}"
            role="tab"
            aria-selected={tab === 'details'}
            tabindex={tab === 'details' ? 0 : -1}
            class="-mb-px border-b-2 px-3 py-1.5 text-sm {tab === 'details' ? 'border-accent font-medium' : 'border-transparent text-muted'}"
            onclick={() => (tab = 'details')}
            onkeydown={tabKeys}>Details</button
          >
          <button
            id="te-tab-history-{task.id}"
            role="tab"
            aria-selected={tab === 'history'}
            tabindex={tab === 'history' ? 0 : -1}
            class="-mb-px border-b-2 px-3 py-1.5 text-sm {tab === 'history' ? 'border-accent font-medium' : 'border-transparent text-muted'}"
            onclick={showHistory}
            onkeydown={tabKeys}>History ({task.merged_count})</button
          >
        </div>
      {/if}
      {#if tab === 'history'}
        <div role="tabpanel" aria-label="History" class="space-y-4">
          {#if !history}
            <p class="text-sm text-subtle">Loading…</p>
          {:else}
            {#each history as item (item.id)}
              <section class="rounded-xl border border-line bg-surface p-3" aria-label={item.key ?? 'Merged note'}>
                <h3 class="mb-2 text-sm font-medium">
                  {#if item.key}<span class="font-mono text-xs text-muted">{item.key}</span>{:else}<span class="chip">Note</span>{/if}
                  {item.title}
                </h3>
                {#if !item.entries.length}<p class="text-sm text-subtle">Nothing written on it.</p>{/if}
                <ol class="space-y-2">
                  {#each item.entries as e (e.id)}
                    <li class="text-sm">
                      <div class="flex flex-wrap items-center gap-1.5 text-xs text-subtle">
                        <span class="chip">{e.label}</span>
                        <time datetime={e.at}>{formatDateTime(e.at)}</time>
                        {#if e.percent_complete !== null}<span class="chip">{e.percent_complete}%</span>{/if}
                        {#if e.sent}
                          <span class="ml-auto">✓ On the main card</span>
                        {:else}
                          <button class="btn btn-ghost ml-auto py-0.5 text-xs" aria-label="Send this {e.label.toLowerCase()} from {item.key ?? 'the note'} to the main card" onclick={() => sendToMain(e.id)}>
                            Send to main card
                          </button>
                        {/if}
                      </div>
                      <p class="mt-0.5 whitespace-pre-wrap"><LinkedText text={e.body} onkey={(k) => void w.openTaskKey(k)} /></p>
                    </li>
                  {/each}
                </ol>
              </section>
            {/each}
          {/if}
        </div>
      {:else}
      <div>
        <label class="label" for="te-title-{task.id}">Title</label>
        <input id="te-title-{task.id}" class="input text-[15px] font-medium" bind:value={draft.title} oninput={edit} onblur={() => save.flush()} />
      </div>
      <div>
        <label class="label" for="te-desc-{task.id}">Description</label>
        <textarea id="te-desc-{task.id}" class="input min-h-32 resize-y" bind:value={draft.description} oninput={edit} onblur={() => save.flush()} placeholder="Scope, context, acceptance criteria"></textarea>
      </div>

      <StepList {w} {task} />

      <div class="rounded-xl border border-line bg-surface p-3">
        <label class="label" for="te-upd-{task.id}">Add an update</label>
        <textarea id="te-upd-{task.id}" class="input min-h-20 resize-y" bind:value={updateBody} onkeydown={onUpdateKey} placeholder="What changed? Enter saves, Shift+Enter for a new line"></textarea>
        <div class="mt-2 flex items-center justify-between gap-2">
          <label class="flex items-center gap-1.5 text-xs text-muted">
            % complete
            <input class="input w-20 py-1.5 text-right tabular-nums" inputmode="numeric" aria-label="Percent complete" bind:value={updatePct} onkeydown={onUpdateKey} placeholder={String(task.percent_complete)} />
          </label>
          <button class="btn" onclick={addUpdate}>Add update</button>
        </div>
      </div>

      <section>
        <div class="mb-2 flex items-center gap-3">
          <h3 class="text-xs font-semibold tracking-wider text-subtle uppercase">Updates ({updates.length})</h3>
          <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-2">
            <div class="h-full rounded-full bg-accent transition-[width]" style="width: {task.percent_complete}%"></div>
          </div>
          <span class="text-sm font-medium tabular-nums">{task.percent_complete}%</span>
        </div>
        {#if updates.length === 0}
          <p class="text-sm text-subtle">No updates yet.</p>
        {:else}
          <ol class="ml-1 space-y-3 border-l border-line">
            {#each updates as u (u.id)}
              <li class="relative pl-5">
                <span class="absolute top-[0.45rem] -left-[0.3rem] size-2 rounded-full ring-2 ring-bg {u.meeting_id === meetingId ? 'bg-accent' : 'bg-subtle'}" aria-hidden="true"></span>
                <div class="flex flex-wrap items-center gap-1.5 text-xs text-subtle">
                  <time datetime={u.created_at}>{formatDateTime(u.created_at)}</time>
                  {#if u.percent_complete !== null}<span class="chip">{u.percent_complete}%</span>{/if}
                  {#if u.meeting_id === meetingId}
                    <span class="chip">This meeting</span>
                    <button class="ml-auto text-subtle hover:text-fg" aria-label="Edit this update" onclick={() => startEdit(u)}>Edit</button>
                    <button class="text-subtle hover:text-danger" aria-label="Remove this update" onclick={() => api.deleteTaskUpdate(u.id).then((v) => w.patchTask(v))}>Remove</button>
                  {/if}
                </div>
                {#if editingUpdate === u.id}
                  <div class="mt-1.5 flex items-start gap-2">
                    <textarea class="input min-h-14 flex-1 text-sm" aria-label="Update text" bind:this={editField} bind:value={editBody} onkeydown={(e) => editKeys(e, true)}></textarea>
                    <label class="flex shrink-0 items-center gap-1 text-xs text-muted">
                      <input class="input w-16 text-right tabular-nums" inputmode="numeric" aria-label="Update percent complete" bind:value={editPct} onkeydown={(e) => editKeys(e, false)} />%
                    </label>
                  </div>
                  <div class="mt-1.5 flex gap-2">
                    <button class="btn btn-primary py-0.5 text-xs" onclick={saveEdit}>Save</button>
                    <button class="btn py-0.5 text-xs" onclick={() => (editingUpdate = null)}>Cancel</button>
                    <span class="self-center text-xs text-subtle">Enter in %, or ⌘Enter, saves · Esc cancels</span>
                  </div>
                {:else if u.body}<p class="mt-0.5 text-sm whitespace-pre-wrap"><LinkedText text={u.body} onkey={(k) => void w.openTaskKey(k)} /></p>{/if}
              </li>
            {/each}
          </ol>
        {/if}
      </section>
      {/if}
    </div>

    <!-- Right: the fields. -->
    <div class="space-y-4">
      <div class="grid grid-cols-2 gap-3">
        <div>
          <label class="label" for="te-status-{task.id}">Status</label>
          <select id="te-status-{task.id}" class="input" bind:value={draft.status} onchange={editNow}>
            {#each TASK_STATUSES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
          </select>
        </div>
        <div>
          <label class="label" for="te-due-{task.id}">Due</label>
          <div class="flex gap-1.5">
            <input
              id="te-due-{task.id}"
              type="date"
              class="input min-w-0 flex-1"
              value={draft.due_date ?? ''}
              onchange={(e) => {
                draft.due_date = e.currentTarget.value || null;
                // A new date gets the default time (Settings → Tasks); no date, no time.
                draft.due_time = draft.due_date ? (draft.due_time ?? company.defaultDueTime) : null;
                void editNow();
              }}
            />
            <input
              type="time"
              class="input w-28 shrink-0"
              aria-label="Due time"
              value={draft.due_time ?? ''}
              disabled={!draft.due_date}
              onchange={(e) => {
                draft.due_time = e.currentTarget.value || company.defaultDueTime;
                void editNow();
              }}
            />
          </div>
        </div>
        <div>
          <label class="label" for="te-sev-{task.id}">Severity</label>
          <select id="te-sev-{task.id}" class="input" bind:value={draft.severity} onchange={editNow}>
            {#each LEVELS as l (l)}<option value={l}>{l}</option>{/each}
          </select>
        </div>
        <div>
          <label class="label" for="te-crit-{task.id}">Criticality</label>
          <select id="te-crit-{task.id}" class="input" bind:value={draft.criticality} onchange={editNow}>
            {#each LEVELS as l (l)}<option value={l}>{l}</option>{/each}
          </select>
        </div>
      </div>
      {#if task.effective_status !== task.status}
        <p class="-mt-2 text-xs text-orange-700 dark:text-orange-300">Shown as Delayed: past its due time</p>
      {/if}

      <MultiPicker
        label="Assignees"
        placeholder="Type a name, Enter to assign"
        items={people}
        selected={assigneeIds}
        primaryMode
        canBePrimary={(id) => !id.startsWith('team:')}
        labelFor={(id) => (id.startsWith('team:') ? w.teamName(id.slice(5)) : w.contactName(id))}
        onchange={setAssignees}
      />

      <MultiPicker
        label="Decisions (this meeting)"
        placeholder={decisions.length ? 'Type to link a decision' : 'No decisions in this meeting yet'}
        items={decisions}
        selected={linkedDecisions}
        onchange={(ids) => save.now(() => w.setTaskDecisions(task.id, ids))}
      />

      {#if !task.merged_into_id}
        <button class="btn w-full text-sm" onclick={() => save.flush().then(() => (w.merging = { into: task.id, items: [] }))}>
          Merge others into this…
        </button>
      {/if}
      <p class="text-xs text-subtle">Created {formatDateTime(task.created_at)}</p>
    </div>
  </div>
</InlineEditor>
