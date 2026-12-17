<script lang="ts">
  import type { Snippet } from 'svelte';
  import { slide } from 'svelte/transition';
  import Icon from '../components/Icon.svelte';
  import type { SaveState } from '../autosave.svelte';
  import type { ItemKind } from '../feed';

  interface Props {
    kind: ItemKind;
    heading: string;
    saveState: SaveState;
    onclose: () => void;
    ondelete: () => void;
    children: Snippet;
  }
  let { kind, heading, saveState, onclose, ondelete, children }: Props = $props();

  let region: HTMLElement | undefined = $state();
  let confirming = $state(false);

  // Bring the editor into view with focus on its first field; give focus back
  // to the feed when it closes so J / K keep working.
  $effect(() => {
    region?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    region?.querySelector<HTMLElement>('input, textarea, select')?.focus();
    return () => document.querySelector<HTMLElement>('[aria-label="Meeting feed"]')?.focus();
  });

  // Esc and Cmd/Ctrl+Enter both save and close: Done from the keyboard.
  function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape' || (e.key === 'Enter' && (e.metaKey || e.ctrlKey))) {
      e.preventDefault();
      onclose();
    }
  }

  const saveText: Record<SaveState, string> = {
    idle: '',
    pending: 'Editing…',
    saving: 'Saving…',
    saved: 'Saved',
    error: 'Not saved',
  };
</script>

<!-- Clicks inside the editor must not re-select or re-open the item, and Esc
     closes it; the controls inside are the interactive elements. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  bind:this={region}
  transition:slide={{ duration: 160 }}
  aria-label="{heading} editor"
  data-editor
  class="mt-3 cursor-auto rounded-xl border border-line bg-bg/60 p-4"
  {onkeydown}
  onclick={(e) => e.stopPropagation()}
  ondblclick={(e) => e.stopPropagation()}
>
  <div class="mb-4 flex items-center gap-3">
    <span class="text-xs font-semibold tracking-wider text-subtle uppercase">Editing {kind}</span>
    <span class="text-xs {saveState === 'error' ? 'text-danger' : 'text-subtle'}" aria-live="polite">{saveText[saveState]}</span>
    <span class="flex-1"></span>
    <button class="btn py-1" onclick={onclose}><Icon name="check" size={14} /> Done <span class="kbd">Esc</span></button>
  </div>
  {@render children()}

  <!-- Done again at the bottom, so a long card needn't be scrolled back up.
       Delete sits on the far side, away from it. -->
  <div class="mt-5 flex items-center gap-3 border-t border-line pt-3">
    {#if confirming}
      <span class="text-sm text-muted">Delete this {kind}?</span>
      <button class="btn py-1" onclick={() => (confirming = false)}>Cancel</button>
      <button class="btn btn-danger py-1" onclick={ondelete}>Delete</button>
    {:else}
      <button class="btn btn-ghost py-1 text-danger" onclick={() => (confirming = true)}><Icon name="trash" size={14} /> Delete</button>
    {/if}
    <span class="flex-1"></span>
    <span class="text-xs text-subtle">Esc or ⌘↵ saves and closes</span>
    <button class="btn btn-primary py-1" onclick={onclose}><Icon name="check" size={14} /> Done</button>
  </div>
</section>
