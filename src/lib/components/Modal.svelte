<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    open: boolean;
    title: string;
    description?: string;
    submitLabel?: string;
    danger?: boolean;
    busy?: boolean;
    error?: string;
    wide?: boolean;
    onsubmit: () => void | Promise<void>;
    children?: Snippet;
  }

  let {
    open = $bindable(),
    title,
    description,
    submitLabel = 'Save',
    danger = false,
    busy = false,
    error,
    wide = false,
    onsubmit,
    children,
  }: Props = $props();

  let dialog: HTMLDialogElement | undefined = $state();
  let form: HTMLFormElement | undefined = $state();
  const titleId = `modal-${Math.random().toString(36).slice(2)}`;
  const mod = navigator.userAgent.includes('Mac') ? '⌘' : 'Ctrl';

  // Native <dialog>: showModal() makes the rest of the page inert, traps Tab,
  // and closes on Esc. Focus goes to [data-autofocus], else the first field,
  // else Cancel (the safe choice for confirmations).
  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
      const target =
        dialog.querySelector<HTMLElement>('[data-autofocus]') ??
        dialog.querySelector<HTMLElement>('.modal-body :is(input, select, textarea)') ??
        dialog.querySelector<HTMLElement>('[data-cancel]');
      target?.focus();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  });

  // Cmd/Ctrl+Enter submits from anywhere, including multi-line text areas.
  $effect(() => {
    if (!form) return;
    const el = form;
    const onkey = (e: KeyboardEvent) => {
      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        el.requestSubmit();
      }
    };
    el.addEventListener('keydown', onkey);
    return () => el.removeEventListener('keydown', onkey);
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!busy) void onsubmit();
  }
</script>

<dialog
  bind:this={dialog}
  onclose={() => (open = false)}
  aria-labelledby={titleId}
  class="modal m-auto w-full rounded-2xl border border-line bg-surface p-0 text-fg shadow-2xl backdrop:bg-black/40 backdrop:backdrop-blur-[2px] {wide
    ? 'max-w-3xl'
    : 'max-w-lg'}"
>
  {#if open}
    <form bind:this={form} onsubmit={submit} novalidate>
      <header class="px-6 pt-5 pb-1">
        <h2 id={titleId} class="text-base font-semibold">{title}</h2>
        {#if description}
          <p class="mt-1 text-sm text-muted">{description}</p>
        {/if}
      </header>
      <div class="modal-body max-h-[65vh] space-y-4 overflow-y-auto px-6 py-4">
        {@render children?.()}
      </div>
      {#if error}
        <p role="alert" class="mx-6 mb-2 rounded-lg bg-danger-soft px-3 py-2 text-sm text-danger">
          {error}
        </p>
      {/if}
      <footer class="flex items-center justify-between gap-2 border-t border-line px-6 py-3.5">
        <span class="text-xs text-subtle">
          <span class="kbd">Esc</span> cancel · <span class="kbd">{mod}</span><span class="kbd">↵</span> save
        </span>
        <div class="flex gap-2">
          <button type="button" class="btn" data-cancel onclick={() => (open = false)}>
            Cancel
          </button>
          <button type="submit" class="btn {danger ? 'btn-danger' : 'btn-primary'}" disabled={busy}>
            {busy ? 'Saving…' : submitLabel}
          </button>
        </div>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  dialog[open] {
    animation: pop 140ms ease-out;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
  }
</style>
