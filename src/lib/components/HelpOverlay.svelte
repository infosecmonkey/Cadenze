<script lang="ts">
  import { palette } from '../palette.svelte';
  import { SHORTCUTS } from '../shortcuts';

  let dialog: HTMLDialogElement | undefined = $state();
  let closeBtn: HTMLButtonElement | undefined = $state();

  $effect(() => {
    if (!dialog) return;
    if (palette.helpOpen && !dialog.open) {
      dialog.showModal();
      closeBtn?.focus();
    } else if (!palette.helpOpen && dialog.open) {
      dialog.close();
    }
  });
</script>

<dialog
  bind:this={dialog}
  onclose={() => (palette.helpOpen = false)}
  aria-labelledby="help-title"
  class="m-auto w-full max-w-3xl rounded-2xl border border-line bg-surface p-0 text-fg shadow-2xl backdrop:bg-black/40"
>
  <div class="flex items-center justify-between border-b border-line px-6 py-4">
    <h2 id="help-title" class="text-base font-semibold">Keyboard shortcuts</h2>
    <button bind:this={closeBtn} class="btn" onclick={() => (palette.helpOpen = false)}>Close <span class="kbd">Esc</span></button>
  </div>
  <div class="grid max-h-[70vh] grid-cols-2 gap-x-8 gap-y-6 overflow-y-auto px-6 py-5">
    {#each SHORTCUTS as group (group.title)}
      <section>
        <h3 class="mb-2 text-xs font-semibold tracking-wider text-subtle uppercase">{group.title}</h3>
        <dl class="space-y-1.5">
          {#each group.items as s (s.label)}
            <div class="flex items-start justify-between gap-4 text-sm">
              <dt class="text-muted">{s.label}</dt>
              <dd class="flex shrink-0 gap-1">{#each s.keys as k, i (i)}<span class="kbd">{k}</span>{/each}</dd>
            </div>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</dialog>
