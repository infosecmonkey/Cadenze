<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import MultiPicker from '../components/MultiPicker.svelte';
  import { toast } from '../state.svelte';
  import { errorMessage } from '../types';
  import type { WorkspaceState } from './state.svelte';

  let { w }: { w: WorkspaceState } = $props();

  let open = $state(false);
  let into = $state('');
  let items = $state<string[]>([]);
  let busy = $state(false);
  let error = $state('');

  // Opened by w.merging (from a task's or note's card, or the palette).
  $effect(() => {
    if (w.merging) {
      into = w.merging.into ?? '';
      items = [...w.merging.items];
      error = '';
      open = true;
    }
  });
  $effect(() => {
    if (!open) w.merging = null;
  });

  const tasks = $derived((w.ws?.tasks ?? []).filter((t) => !t.merged_into_id));
  const snippet = (s: string) => (s.length > 60 ? `${s.slice(0, 60)}…` : s);
  const choosable = $derived([
    ...tasks.filter((t) => t.id !== into).map((t) => ({ id: `task:${t.id}`, label: `${t.task_key} ${t.title}`, sublabel: 'Task' })),
    ...(w.ws?.notes ?? []).map((n) => ({ id: `note:${n.id}`, label: snippet(n.body.split('\n')[0] ?? ''), sublabel: 'Note' })),
  ]);
  const labelFor = (id: string) => {
    const t = w.task(id.slice(5));
    if (t) return `${t.task_key} ${t.title}`;
    const n = w.ws?.notes.find((x) => x.id === id.slice(5));
    return n ? snippet(n.body) : 'Removed';
  };
  const target = $derived(tasks.find((t) => t.id === into));

  async function submit() {
    if (!into) return void (error = 'Pick the task to keep');
    const picked = items.filter((i) => i !== `task:${into}`);
    if (!picked.length) return void (error = 'Pick at least one task or note to merge in');
    busy = true;
    error = '';
    try {
      const v = await w.merge(into, picked);
      open = false;
      toast.success(`Merged into ${v.task_key}. Their history is on its History tab.`);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title="Merge into one task"
  description="The task you keep stays as it is, key and all. Merged tasks are closed as “Merged into {target?.task_key ?? 'it'}” and merged notes leave the feed; everything they said is kept on its History tab, where you can send any of it to the main card."
  submitLabel="Merge"
  {busy}
  {error}
  onsubmit={submit}
>
  <div class="space-y-4">
    <div>
      <label class="label" for="merge-into">Keep this task</label>
      <select id="merge-into" class="input" bind:value={into}>
        <option value="" disabled>Choose a task</option>
        {#each tasks as t (t.id)}<option value={t.id}>{t.task_key} {t.title}</option>{/each}
      </select>
    </div>
    <MultiPicker
      label="Merge these into it"
      placeholder="Type a task key, title or note, Enter to add"
      items={choosable}
      selected={items.filter((i) => i !== `task:${into}`)}
      {labelFor}
      onchange={(ids) => (items = ids)}
    />
  </div>
</Modal>
