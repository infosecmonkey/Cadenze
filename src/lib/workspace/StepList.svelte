<script lang="ts">
  import { tick } from 'svelte';
  import { api } from '../api';
  import { toast } from '../state.svelte';
  import { errorMessage, type TaskStep, type TaskView } from '../types';
  import type { WorkspaceState } from './state.svelte';

  interface Props {
    w: WorkspaceState;
    task: TaskView;
  }
  let { w, task }: Props = $props();

  // Next steps: short lines of what comes next, each one a task in waiting.
  let adding = $state('');
  let editing = $state<string | null>(null);
  let editBody = $state('');
  let editField: HTMLInputElement | undefined = $state();
  const open = $derived(task.steps.filter((s) => !s.done && !s.converted_task_id).length);

  async function run(fn: () => Promise<TaskView>) {
    try {
      w.patchTask(await fn());
      return true;
    } catch (e) {
      toast.error(errorMessage(e));
      return false;
    }
  }

  async function add() {
    const body = adding.trim();
    if (!body) return;
    // Cleared now, so the next step can be typed while this one saves.
    adding = '';
    if (!(await run(() => api.addTaskStep(task.id, body))) && !adding) adding = body;
  }

  async function startEdit(s: TaskStep) {
    editing = s.id;
    editBody = s.body;
    await tick();
    editField?.focus();
  }

  async function saveEdit(s: TaskStep) {
    const body = editBody.trim();
    if (body && body !== s.body) await run(() => api.editTaskStep(s.id, body));
    editing = null;
  }

  async function convert(s: TaskStep) {
    try {
      const r = await api.convertTaskStep(s.id, w.meetingId);
      w.patchTask(r.from);
      w.patchTask(r.created);
      toast.success(`Made ${r.created.task_key}`, { label: 'Open', run: () => w.showTask(r.created.id) });
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
</script>

<section aria-label="Next steps" data-testid="next-steps">
  <h3 class="mb-1.5 text-xs font-semibold tracking-wider text-subtle uppercase">
    Next steps{#if task.steps.length}&nbsp;({open} to do){/if}
  </h3>
  {#if task.steps.length}
    <ul class="mb-2 space-y-1">
      {#each task.steps as s (s.id)}
        <li class="group flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            class="size-4 shrink-0 accent-(--accent)"
            checked={s.done || !!s.converted_task_id}
            disabled={!!s.converted_task_id}
            aria-label="Done: {s.body}"
            onchange={(e) => run(() => api.setTaskStepDone(s.id, e.currentTarget.checked))}
          />
          {#if editing === s.id}
            <input
              bind:this={editField}
              class="input min-w-0 flex-1 py-1 text-sm"
              aria-label="Edit next step"
              bind:value={editBody}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void saveEdit(s);
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  editing = null;
                }
              }}
              onblur={() => saveEdit(s)}
            />
          {:else}
            <span class="min-w-0 flex-1 {s.done || s.converted_task_id ? 'text-subtle line-through' : ''}">{s.body}</span>
          {/if}
          {#if s.converted_key}
            <button class="shrink-0 font-mono text-xs text-accent hover:underline" title="This step is now its own task" onclick={() => w.openTaskKey(s.converted_key!)}>
              → {s.converted_key}
            </button>
          {:else if editing !== s.id}
            <span class="flex shrink-0 gap-1 opacity-60 group-focus-within:opacity-100 group-hover:opacity-100">
              <button class="btn btn-ghost py-0.5 text-xs" aria-label="Make it a task: {s.body}" onclick={() => convert(s)}>Make it a task</button>
              <button class="btn btn-ghost py-0.5 text-xs" aria-label="Edit: {s.body}" onclick={() => startEdit(s)}>Edit</button>
              <button class="btn btn-ghost py-0.5 text-xs text-danger" aria-label="Remove: {s.body}" onclick={() => run(() => api.deleteTaskStep(s.id))}>Remove</button>
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  <input
    class="input py-1.5 text-sm"
    aria-label="Add a next step"
    placeholder="Add a next step. Enter saves"
    bind:value={adding}
    onkeydown={(e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        void add();
      }
    }}
  />
</section>
