<script lang="ts">
  import { fly } from 'svelte/transition';
  import { toast } from '../state.svelte';
  import Icon from './Icon.svelte';
</script>

<div class="pointer-events-none fixed right-5 bottom-5 z-50 flex flex-col items-end gap-2" aria-live="polite">
  {#each toast.items as t (t.id)}
    <div
      transition:fly={{ y: 8, duration: 160 }}
      role={t.kind === 'error' ? 'alert' : 'status'}
      class="pointer-events-auto flex max-w-sm items-start gap-2.5 rounded-xl border border-line bg-surface px-4 py-3 text-sm shadow-lg"
    >
      <span class={t.kind === 'error' ? 'text-danger' : 'text-success'}>
        <Icon name={t.kind === 'error' ? 'x' : 'check'} />
      </span>
      <span class="flex-1">{t.message}</span>
      {#if t.action}
        {@const action = t.action}
        <button
          class="font-medium text-accent hover:underline"
          onclick={() => {
            toast.dismiss(t.id);
            action.run();
          }}
        >
          {action.label}
        </button>
      {/if}
      <button class="text-subtle hover:text-fg" aria-label="Dismiss" onclick={() => toast.dismiss(t.id)}>
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>
