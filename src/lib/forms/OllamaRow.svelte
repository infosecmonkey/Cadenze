<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { formatBytes } from '../files';
  import { errorMessage, type OllamaModel } from '../types';

  // One Ollama machine in Settings → AI: its address and the models it has.
  interface Props {
    /** "Ollama" or "OllamaRemote": ids are model-<id>. */
    id: string;
    label: string;
    url: string;
    model: string;
    /** The remote machine's name, shown in "Summarize with" and the minutes. */
    name?: string;
    urlId: string;
    remote?: boolean;
  }
  let { id, label, url = $bindable(), model = $bindable(), name = $bindable(), urlId, remote = false }: Props = $props();

  let state = $state<{ loading: boolean; models: OllamaModel[]; error: string | null; asked: boolean }>({
    loading: false,
    models: [],
    error: null,
    asked: false,
  });

  async function load() {
    // A remote with no address yet has nothing to ask.
    if (!url.trim()) {
      state = { loading: false, models: [], error: null, asked: false };
      return;
    }
    state.loading = true;
    try {
      const list = await api.ollamaModels(url);
      state = { loading: false, models: list, error: null, asked: true };
      // Nothing chosen yet: take the first, so Summarize just works.
      if (!model && list[0]) model = list[0].name;
    } catch (e) {
      state = { loading: false, models: [], error: errorMessage(e), asked: true };
    }
  }
  onMount(load);
</script>

<div class="grid grid-cols-[8rem_1fr_1fr] items-end gap-3 p-3">
  <div class="pb-2 text-sm font-medium">
    {label}
    <div class="text-xs font-normal text-subtle">{remote ? 'Another machine, privately' : 'This Mac'}</div>
  </div>
  <div>
    <div class="flex items-center justify-between">
      <label class="label" for="model-{id}">Model</label>
      <button type="button" class="mb-1 text-xs text-accent hover:underline" onclick={load} disabled={state.loading}>
        {state.loading ? 'Checking…' : 'Refresh'}
      </button>
    </div>
    <select id="model-{id}" class="input font-mono text-xs" bind:value={model} disabled={!state.models.length && !model}>
      {#if !state.models.length}<option value="">{model ? '' : 'No models found'}</option>{/if}
      {#each state.models as m (m.name)}<option value={m.name}>{m.name} · {formatBytes(m.size)}</option>{/each}
      <!-- Keep a saved choice visible even if Ollama no longer lists it. -->
      {#if model && !state.models.some((m) => m.name === model)}
        <option value={model}>{model} (not found)</option>
      {/if}
    </select>
  </div>
  <div>
    <label class="label" for={urlId}>Address</label>
    <input
      id={urlId}
      class="input font-mono text-xs"
      bind:value={url}
      onchange={load}
      placeholder={remote ? 'http://home-server:11434' : 'http://localhost:11434'}
      autocomplete="off"
    />
  </div>
  {#if remote}
    <div class="col-span-3">
      <label class="label" for="{urlId}-name">Name <span class="font-normal text-subtle">(shown in "Summarize with" and the minutes)</span></label>
      <input id="{urlId}-name" class="input" bind:value={name} placeholder="Home server" autocomplete="off" />
    </div>
  {/if}
  {#if !state.loading}
    {#if state.error}
      <p class="col-span-3 text-xs text-danger" role="alert">{state.error}</p>
    {:else if remote && !url.trim()}
      <p class="col-span-3 text-xs text-muted">
        Optional. For Ollama on another machine you reach over Tailscale or your network: set <code class="font-mono">OLLAMA_HOST=0.0.0.0</code> there, enter its address here, then press Refresh. Transcripts go to that machine only.
      </p>
    {:else if state.asked && !state.models.length}
      <p class="col-span-3 text-xs text-muted">
        Ollama is running but has no models yet. Run <code class="font-mono">ollama pull</code> and a model name from ollama.com/library {remote ? 'on that machine' : 'in Terminal'}, then press Refresh.
      </p>
    {/if}
  {/if}
</div>
