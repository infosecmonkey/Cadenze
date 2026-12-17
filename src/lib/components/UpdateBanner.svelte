<script lang="ts">
  import { fly } from 'svelte/transition';
  import { formatBytes } from '../files';
  import { updates } from '../updater.svelte';

  const show = $derived(
    !updates.dismissed && (updates.status === 'available' || updates.status === 'installing' || (updates.status === 'error' && !!updates.version)),
  );
</script>

{#if show}
  <div
    class="fixed top-4 right-5 z-40 w-80 rounded-xl border border-line bg-surface p-4 text-sm text-fg shadow-lg"
    role="status"
    aria-live="polite"
    transition:fly={{ y: -12, duration: 150 }}
  >
    {#if updates.status === 'installing'}
      <p class="font-medium">Updating to Cadenze {updates.version}…</p>
      <p class="mt-1 text-xs text-muted">
        {updates.total ? `${formatBytes(updates.downloaded)} of ${formatBytes(updates.total)}` : 'Downloading'}. Cadenze restarts when it's done.
      </p>
    {:else if updates.status === 'error'}
      <p class="font-medium text-danger">The update didn't install</p>
      <p class="mt-1 text-xs break-words text-muted">{updates.error}</p>
      <div class="mt-3 flex justify-end">
        <button type="button" class="btn" onclick={() => (updates.dismissed = true)}>Close</button>
      </div>
    {:else}
      <p class="font-medium">Cadenze {updates.version} is available</p>
      <p class="mt-1 text-xs text-muted">You have {updates.current || 'an older version'}. Your data stays as it is.</p>
      <div class="mt-3 flex justify-end gap-2">
        <button type="button" class="btn" onclick={() => (updates.dismissed = true)}>Later</button>
        <button type="button" class="btn btn-primary" onclick={() => updates.install()}>Update and restart</button>
      </div>
    {/if}
  </div>
{/if}
