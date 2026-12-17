<script lang="ts">
  import type { Snippet } from 'svelte';
  import { nav } from '../state.svelte';
  import { pathTo, routeKey } from '../tree';

  interface Props {
    title: string;
    subtitle?: Snippet;
    actions?: Snippet;
  }
  let { title, subtitle, actions }: Props = $props();

  // Breadcrumbs come from the sidebar tree, so they always match it.
  // A meeting's minutes page sits one level below the meeting itself.
  const crumbs = $derived(
    nav.route.kind === 'report'
      ? pathTo(nav.tree, `meeting:${nav.route.meetingId}`)
      : pathTo(nav.tree, routeKey(nav.route)).slice(0, -1),
  );
</script>

<header class="mb-8">
  {#if crumbs.length}
    <nav aria-label="Breadcrumb" class="mb-2 flex flex-wrap items-center gap-1 text-xs text-subtle">
      {#each crumbs as c, i (c.key)}
        {#if i > 0}<span aria-hidden="true">/</span>{/if}
        <button class="rounded px-1 hover:text-fg" onclick={() => nav.go(c.route)}>{c.label}</button>
      {/each}
    </nav>
  {/if}
  <div class="flex items-start justify-between gap-4">
    <div class="min-w-0">
      <h1 class="page-title truncate">{title}</h1>
      {#if subtitle}
        <div class="mt-1.5 flex flex-wrap items-center gap-2 text-sm text-muted">{@render subtitle()}</div>
      {/if}
    </div>
    {#if actions}
      <div class="flex shrink-0 items-center gap-2">{@render actions()}</div>
    {/if}
  </div>
</header>
