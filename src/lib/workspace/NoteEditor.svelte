<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { api } from '../api';
  import { toast } from '../state.svelte';
  import { errorMessage } from '../types';
  import { Autosave } from '../autosave.svelte';
  import type { Note } from '../types';
  import InlineEditor from './InlineEditor.svelte';
  import type { WorkspaceState } from './state.svelte';

  let { w, note }: { w: WorkspaceState; note: Note } = $props();

  const save = new Autosave();
  // svelte-ignore state_referenced_locally
  let body = $state(note.body);

  function edit() {
    if (!body.trim()) return; // a note can't be empty; delete it instead
    const value = body;
    save.schedule(() => api.updateNote(note.id, value).then((n) => w.patchNote(n)));
  }

  // However the card is left, save it and offer Undo back to how it was opened.
  const opened = untrack(() => note.body);
  onDestroy(() => {
    const id = note.id;
    void save.flush().then(() => {
      const now = w.ws?.notes.find((n) => n.id === id);
      if (!now || now.body === opened) return;
      toast.success('Saved the note', {
        label: 'Undo',
        run: () =>
          void api
            .updateNote(id, opened)
            .then((n) => {
              w.patchNote(n);
              toast.success('The note is back as it was');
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

<InlineEditor kind="note" heading="Note" saveState={save.state} onclose={close} ondelete={() => w.deleteNote(note.id)}>
  <label class="label" for="ne-body-{note.id}">Note <span class="font-normal text-subtle">(Markdown)</span></label>
  <textarea id="ne-body-{note.id}" class="input min-h-48 resize-y" bind:value={body} oninput={edit} onblur={() => save.flush()}></textarea>
  <div class="mt-2 flex justify-end">
    <button class="btn btn-ghost text-xs" onclick={() => save.flush().then(() => (w.merging = { into: null, items: [`note:${note.id}`] }))}>
      Merge into a task…
    </button>
  </div>
</InlineEditor>
