<script lang="ts">
  import { sideLabel } from '../company.svelte';
  import { onDestroy, untrack } from 'svelte';
  import MultiPicker from '../components/MultiPicker.svelte';
  import { api } from '../api';
  import { toast } from '../state.svelte';
  import { errorMessage } from '../types';
  import { Autosave } from '../autosave.svelte';
  import type { DecisionInput, DecisionView } from '../types';
  import InlineEditor from './InlineEditor.svelte';
  import type { WorkspaceState } from './state.svelte';

  let { w, decision }: { w: WorkspaceState; decision: DecisionView } = $props();

  const save = new Autosave();
  // svelte-ignore state_referenced_locally
  let draft = $state<DecisionInput>({
    title: decision.title,
    body: decision.body,
    decided_by: [...decision.decided_by],
    task_ids: [...decision.task_ids],
  });

  // Links can also change from the task side while this is open; keep tags current.
  $effect(() => {
    draft.task_ids = [...decision.task_ids];
  });

  const people = $derived(
    w.liveContacts.map((c) => ({
      id: c.id,
      label: c.full_name,
      sublabel: `${c.customer_id === null ? 'Shared · ' : ''}${sideLabel(c.team)} · ${c.organization}`,
    })),
  );
  const tasks = $derived(w.ws!.tasks.map((t) => ({ id: t.id, label: `${t.task_key} ${t.title}` })));

  function persist() {
    const input = $state.snapshot(draft);
    return api.updateDecision(decision.id, input).then((d) => w.patchDecision(d));
  }
  function edit() {
    if (draft.title.trim()) save.schedule(persist);
  }
  function editNow() {
    if (draft.title.trim()) void save.now(persist);
  }

  // However the card is left, save it and offer Undo back to how it was opened.
  const shape = (d: DecisionInput) => JSON.stringify([d.title, d.body, d.decided_by, d.task_ids]);
  const opened = untrack(() => $state.snapshot(draft));
  onDestroy(() => {
    const id = decision.id;
    void save.flush().then(() => {
      const now = w.ws?.decisions.find((d) => d.id === id);
      if (!now || shape(now) === shape(opened)) return;
      toast.success('Saved the decision', {
        label: 'Undo',
        run: () =>
          void api
            .updateDecision(id, opened)
            .then((d) => {
              w.patchDecision(d);
              toast.success('The decision is back as it was');
            })
            .catch((e) => toast.error(errorMessage(e))),
      });
    });
  });

  async function close() {
    await save.flush();
    w.closeEditor();
  }
</script>

<InlineEditor kind="decision" heading="Decision" saveState={save.state} onclose={close} ondelete={() => w.deleteDecision(decision.id)}>
  <div class="grid gap-x-8 gap-y-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
    <div class="space-y-4">
      <div>
        <label class="label" for="de-title-{decision.id}">Decision</label>
        <input id="de-title-{decision.id}" class="input text-[15px] font-medium" bind:value={draft.title} oninput={edit} onblur={() => save.flush()} />
      </div>
      <div>
        <label class="label" for="de-body-{decision.id}">Details <span class="font-normal text-subtle">(Markdown)</span></label>
        <textarea id="de-body-{decision.id}" class="input min-h-32 resize-y" bind:value={draft.body} oninput={edit} onblur={() => save.flush()} placeholder="Context, rationale, conditions"></textarea>
      </div>
    </div>
    <div class="space-y-4">
      <MultiPicker
        label="Tagged tasks"
        placeholder="Type a key or title"
        items={tasks}
        selected={draft.task_ids}
        onchange={(ids) => {
          draft.task_ids = ids;
          editNow();
        }}
      />
      <MultiPicker
        label="Decided by"
        items={people}
        selected={draft.decided_by}
        labelFor={(id) => w.contactName(id)}
        onchange={(ids) => {
          draft.decided_by = ids;
          editNow();
        }}
      />
    </div>
  </div>
</InlineEditor>
