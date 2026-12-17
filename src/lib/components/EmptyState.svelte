<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    icon: IconName;
    title: string;
    text?: string;
    children?: Snippet;
  }
  let { icon, title, text, children }: Props = $props();
</script>

<div class="flex flex-col items-center rounded-2xl border border-dashed border-line px-6 py-10 text-center">
  <div class="mb-3 rounded-xl bg-surface-2 p-2.5 text-muted"><Icon name={icon} size={20} /></div>
  <p class="font-medium">{title}</p>
  {#if text}<p class="mt-1 max-w-sm text-sm text-muted">{text}</p>{/if}
  {#if children}<div class="mt-4">{@render children()}</div>{/if}
</div>
