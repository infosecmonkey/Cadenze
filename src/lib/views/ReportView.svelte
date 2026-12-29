<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { syncWatch } from '../sync.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import { api } from '../api';
  import { Autosave } from '../autosave.svelte';
  import { formatDateTime } from '../format';
  import MinutesPreview from '../report/MinutesPreview.svelte';
  import ActionItemsDialog from '../report/ActionItemsDialog.svelte';
  import ActionItemsPreview from '../report/ActionItemsPreview.svelte';
  import SendDialog from '../report/SendDialog.svelte';
  import TranscriptPanel from '../report/TranscriptPanel.svelte';
  import Modal from '../components/Modal.svelte';
  import { nav, toast } from '../state.svelte';
  import {
    errorMessage,
    PROVIDERS,
    providerLabel,
    type Contact,
    type Meeting,
    type Minutes,
    type Provider,
    type ReportView,
    type Settings,
  } from '../types';

  let { meetingId }: { meetingId: string } = $props();

  let meeting = $state<Meeting | null>(null);
  let minutes = $state<Minutes | null>(null);
  let reports = $state<ReportView[]>([]);
  let contacts = $state<Contact[]>([]);
  let defaults = $state<string[]>([]);
  let settings = $state<Settings | null>(null);
  let summary = $state('');
  let generating = $state(false);
  let sendOpen = $state(false);
  let actionsOpen = $state(false);
  let sending = $state<ReportView | null>(null);
  let provider = $state<Provider>('Anthropic');
  let keys = $state<Record<Provider, boolean> | null>(null);
  let summarizing = $state(false);
  let promptOpen = $state(false);
  let promptText = $state('');
  const save = new Autosave();

  async function load() {
    try {
      meeting = await api.getMeeting(meetingId);
      const series = await api.getSeries(meeting.series_id);
      const [m, r, c, d, s] = await Promise.all([
        api.getMinutes(meetingId),
        api.listReports(meetingId),
        api.listContacts(series.customer_id),
        api.listDistribution(series.id),
        api.getSettings(),
      ]);
      [minutes, reports, contacts, settings] = [m, r, c, s];
      defaults = d.map((x) => x.contact_id);
      summary = meeting.ai_summary ?? '';
      provider = s.ai.default_provider;
      keys = await api.aiKeyStatus();
      void checkOllama();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  onMount(load);

  // A PDF or edit from another Mac arrived: refresh the versions list.
  let seenSync = untrack(() => syncWatch.changes);
  $effect(() => {
    if (syncWatch.changes !== seenSync) {
      seenSync = syncWatch.changes;
      api.listReports(meetingId).then((r) => (reports = r), () => {});
    }
  });

  function editSummary() {
    const text = summary;
    save.schedule(async () => {
      meeting = await api.setMeetingSummary(meetingId, text);
      minutes = await api.getMinutes(meetingId);
    });
  }

  // For matching transcript voices: who was there first, then everyone else.
  const people = $derived([
    ...new Set([
      ...(minutes?.attendees.flatMap((g) => g.people.map((p) => p.name)) ?? []),
      ...(minutes?.absent.map((p) => p.name) ?? []),
      ...contacts.map((c) => c.full_name),
    ]),
  ]);

  const chosen = $derived(PROVIDERS.find((p) => p.value === provider)!);
  const hasKey = $derived(!!keys?.[provider]);
  const MODEL_FIELD = { Anthropic: 'anthropic_model', OpenAI: 'openai_model', Gemini: 'gemini_model', AzureOpenAI: 'azure_deployment', Ollama: 'ollama_model', OllamaRemote: 'ollama_remote_model' } as const;
  // Ollama with no saved model uses the first one it has installed (as the backend does).
  let ollamaInstalled = $state<Partial<Record<Provider, string | null>>>({});
  async function checkOllama() {
    if (!settings) return;
    const ai = settings.ai;
    const ask = async (p: Provider, url: string, saved: string) => {
      if (saved.trim() || !url.trim()) return;
      ollamaInstalled[p] = await api
        .ollamaModels(url)
        .then((list) => list[0]?.name ?? null)
        .catch(() => null);
    };
    await Promise.all([ask('Ollama', ai.ollama_url, ai.ollama_model), ask('OllamaRemote', ai.ollama_remote_url, ai.ollama_remote_model)]);
  }
  const savedModel = $derived(settings?.ai[MODEL_FIELD[provider]]?.trim() ?? '');
  const remoteUrl = $derived(settings?.ai.ollama_remote_url.trim() ?? '');
  const hasModel = $derived(
    (!!savedModel &&
      (provider !== 'AzureOpenAI' || !!settings?.ai.azure_endpoint.trim()) &&
      (provider !== 'OllamaRemote' || !!remoteUrl)) ||
      ((provider === 'Ollama' || provider === 'OllamaRemote') && !!ollamaInstalled[provider]),
  );
  const label = $derived(providerLabel(provider, settings?.ai));
  const remoteHost = $derived(remoteUrl.replace(/^\w+:\/\//, '').replace(/\/.*$/, ''));

  async function showPrompt() {
    try {
      promptText = await api.summaryPrompt(meetingId);
      promptOpen = true;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  // Nothing is sent anywhere until this runs, with the provider picked above.
  async function summarize() {
    promptOpen = false;
    summarizing = true;
    try {
      await save.flush();
      meeting = await api.summarizeMeeting(meetingId, provider);
      summary = meeting.ai_summary ?? '';
      minutes = await api.getMinutes(meetingId);
      toast.success(`Summary written by ${meeting.summary_provider}`);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      summarizing = false;
    }
  }

  async function generate() {
    generating = true;
    try {
      await save.flush();
      const r = await api.generateReport(meetingId);
      reports = [r, ...reports];
      toast.success(`Version ${r.version} generated`);
      await nav.refresh();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      generating = false;
    }
  }

  function openSend(r: ReportView) {
    sending = r;
    sendOpen = true;
  }

  const run = (fn: () => Promise<unknown>) => fn().catch((e) => toast.error(errorMessage(e)));
  const latest = $derived(reports[0]);
  const reached = (r: ReportView) => new Set(r.distributions.filter((d) => d.status !== 'Failed').map((d) => d.contact_id)).size;
</script>

{#if meeting && minutes && settings}
  <div class="page max-w-6xl">
    <PageHeader title="Minutes">
      {#snippet subtitle()}
        <span>{minutes!.title}</span><span>·</span><span>{minutes!.date}</span>
      {/snippet}
      {#snippet actions()}
        <button class="btn" onclick={() => nav.go({ kind: 'meeting', meetingId })}>Back to meeting</button>
        <button class="btn" onclick={() => (actionsOpen = true)} title="Email each owner their own tasks and deadlines">Send action items</button>
        <button class="btn btn-primary" onclick={generate} disabled={generating}>
          {generating ? 'Generating…' : latest ? `Generate v${latest.version + 1}` : 'Generate PDF'}
        </button>
      {/snippet}
    </PageHeader>

    {#if meeting.status !== 'Completed'}
      <p class="mb-5 rounded-xl border border-line bg-surface-2 px-4 py-3 text-sm text-muted">
        This meeting {meeting.status === 'InProgress' ? 'is still running' : "hasn't started"}. You can generate minutes now, but they usually come after Stop.
      </p>
    {/if}

    <div class="grid gap-6 lg:grid-cols-[minmax(0,1fr)_22rem]">
      <div class="space-y-6">
        <section class="card">
          <div class="mb-2 flex items-center justify-between">
            <label class="card-title" for="minutes-summary">
              Summary
              {#if meeting.summary_provider}<span class="chip">AI-generated · {meeting.summary_provider}</span>{/if}
            </label>
            <span class="text-xs text-subtle" aria-live="polite">{save.state === 'saved' ? 'Saved' : save.state === 'saving' ? 'Saving…' : ''}</span>
          </div>
          <textarea
            id="minutes-summary"
            class="input min-h-28 resize-y"
            bind:value={summary}
            oninput={editSummary}
            onblur={() => save.flush()}
            placeholder="A few lines on what the meeting covered, or let AI draft it below. Leave empty to omit."
          ></textarea>
          <div class="mt-3 flex flex-wrap items-center gap-2 border-t border-line pt-3">
            <label class="text-xs text-muted" for="ai-provider">Summarize with</label>
            <select id="ai-provider" class="input w-48 py-1 text-xs" bind:value={provider}>
              {#each PROVIDERS as p (p.value)}<option value={p.value}>{providerLabel(p.value, settings.ai)}</option>{/each}
            </select>
            <button class="btn btn-primary py-1 text-xs" onclick={summarize} disabled={summarizing || !hasKey || !hasModel}>
              {summarizing ? 'Summarizing…' : summary ? 'Summarize again' : 'Summarize'}
            </button>
            <button class="btn btn-ghost py-1 text-xs" onclick={showPrompt}>See what will be sent</button>
          </div>
          <p class="mt-1.5 text-xs text-subtle">
            {#if !hasKey}
              Add your {chosen.label} API key in Settings → AI first.
            {:else if !hasModel}
              {#if provider === 'Ollama'}
                Ollama isn't running or has no models yet. See Settings → AI.
              {:else if provider === 'OllamaRemote'}
                {remoteUrl ? `Can't reach ${label} (${remoteHost}), or it has no models. Check Tailscale or your network, and Settings → AI.` : "Set the remote Ollama's address in Settings → AI first."}
              {:else if provider === 'AzureOpenAI'}
                Add the Azure OpenAI endpoint and deployment name in Settings → AI first.
              {:else}
                Choose a {chosen.label} model in Settings → AI first.
              {/if}
            {:else if chosen.cloud}
              Sends the transcript and this meeting's items to {chosen.company}. Nothing is sent until you press Summarize.
            {:else}
              {#if provider === 'OllamaRemote'}
                Runs on {settings.ai.ollama_remote_name.trim() || 'the remote machine'} ({remoteHost}) through Ollama ({savedModel || ollamaInstalled[provider]}), over your private network; nothing goes to a cloud service.
              {:else}
                Runs on this Mac through Ollama ({savedModel || ollamaInstalled[provider]}); nothing leaves your computer.
              {/if}
            {/if}
            {#if summary}Summarizing again replaces the text above.{/if}
          </p>
        </section>

        <TranscriptPanel
          meeting={meeting}
          modelId={settings.transcription.model}
          engine={settings.transcription.engine}
          people={people}
          onchange={async (m) => {
            meeting = m;
            minutes = await api.getMinutes(meetingId);
          }}
        />

        <section class="card">
          <h2 class="card-title mb-1">Preview</h2>
          <p class="mb-4 text-xs text-muted">What the PDF will contain. Edit tasks, notes and decisions in the meeting; they show here right away.</p>
          <MinutesPreview m={minutes} />
        </section>

        <ActionItemsPreview {meetingId} refresh={minutes} onsend={() => (actionsOpen = true)} />
      </div>

      <aside class="space-y-3" aria-label="Versions">
        <h2 class="text-sm font-semibold">Versions</h2>
        {#if reports.length === 0}
          <p class="card text-sm text-subtle">No PDF yet. Generate one to send it.</p>
        {/if}
        {#each reports as r (r.id)}
          <article class="card space-y-3 p-4" aria-label="Version {r.version}">
            <div class="flex items-baseline justify-between gap-2">
              <span class="font-semibold">Version {r.version}</span>
              <span class="text-xs text-subtle">{formatDateTime(r.generated_at)}</span>
            </div>
            <p class="truncate font-mono text-[11px] text-muted" title={r.file_name}>{r.file_name}</p>
            {#if !r.on_disk}
              <p class="text-xs text-muted" data-testid="pdf-on-its-way">
                <Icon name="sync" size={12} class="inline" /> The PDF is on its way from your other Mac.
              </p>
            {/if}
            <div class="flex flex-wrap gap-1.5" class:hidden={!r.on_disk}>
              <button class="btn py-1 text-xs" onclick={() => run(() => api.openReport(r.id))}>Open</button>
              <button class="btn py-1 text-xs" onclick={() => run(() => api.revealReport(r.id))}>Show in Finder</button>
              <button class="btn btn-primary py-1 text-xs" onclick={() => openSend(r)}><Icon name="send" size={13} /> {r.distributions.length ? 'Send again' : 'Send'}</button>
            </div>
            {#if r.distributions.length}
              <div class="border-t border-line pt-2">
                <p class="mb-1 text-xs text-muted">Reached {reached(r)} {reached(r) === 1 ? 'person' : 'people'}</p>
                <ul class="space-y-1 text-xs">
                  {#each r.distributions as d (d.id)}
                    {@const who = contacts.find((c) => c.id === d.contact_id)?.full_name ?? d.email}
                    <li class="flex justify-between gap-2">
                      <span class="truncate">{who}</span>
                      <span class="shrink-0 {d.status === 'Failed' ? 'text-danger' : d.status === 'Sent' ? 'text-success' : 'text-muted'}" title={d.error ?? ''}>
                        {d.status === 'Failed' ? '✕ Failed' : d.status === 'Sent' ? '✓ Sent' : '✎ Drafted'} · {formatDateTime(d.sent_at)}
                      </span>
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
          </article>
        {/each}
      </aside>
    </div>
  </div>

  <Modal
    bind:open={promptOpen}
    title="What will be sent to {label}"
    description={chosen.cloud
      ? `Exactly this text goes to ${chosen.company} when you summarize.`
      : provider === 'OllamaRemote'
        ? `Exactly this text goes to ${label} (${remoteHost}).`
        : 'Exactly this text goes to Ollama on this Mac.'}
    submitLabel="Summarize with {label}"
    wide
    onsubmit={summarize}
  >
    <pre class="max-h-[50vh] overflow-auto rounded-xl bg-surface-2 p-3 text-xs whitespace-pre-wrap" aria-label="Prompt">{promptText}</pre>
  </Modal>

  <ActionItemsDialog bind:open={actionsOpen} {meetingId} {settings} />

  <SendDialog
    bind:open={sendOpen}
    report={sending}
    {reports}
    {minutes}
    {contacts}
    {defaults}
    {settings}
    onsent={(updated) => {
      reports = reports.map((r) => (r.id === updated.id ? updated : r));
      void nav.refresh();
    }}
    onsettings={(s) => (settings = s)}
  />
{/if}
