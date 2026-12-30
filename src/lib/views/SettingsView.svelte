<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import { formatBytes, pickFolder } from '../files';
  import OllamaRow from '../forms/OllamaRow.svelte';
  import SyncSettings from '../forms/SyncSettings.svelte';
  import { formatDateTime } from '../format';
  import { palette } from '../palette.svelte';
  import { api } from '../api';
  import { company } from '../company.svelte';
  import { updates } from '../updater.svelte';
  import { nav, toast } from '../state.svelte';
  import {
    errorMessage,
    PROVIDERS,
    type BackupInfo,
    type FluidVoiceStatus,
    type MacWhisperStatus,
    type Provider,
    type Settings,
    type SmtpSecurity,
    type TranscriptionEngine,
    type WhisperModel,
  } from '../types';
  import { isValidEmail } from '../validation';

  let form = $state<Settings | null>(null);
  let password = $state('');
  let hasPassword = $state(false);
  let busy = $state(false);
  let backups = $state<BackupInfo[]>([]);
  let models = $state<WhisperModel[]>([]);
  let keys = $state<Record<Provider, boolean> | null>(null);
  let keyDraft = $state<Record<string, string>>({});
  let modelTimer: ReturnType<typeof setInterval> | undefined;
  // Mirrors ask::DEFAULT_TEMPLATE's placeholders.
  const ASK_PLACEHOLDERS = '{question} {passages} {conversation} {today}';
  // Mirrors ai::DEFAULT_TEMPLATE's placeholders, for the hint text.
  const PLACEHOLDERS = '{meeting} {attendees} {decisions} {tasks} {notes} {transcript}';
  const MODEL_FIELDS: { provider: Provider; field: 'anthropic_model' | 'openai_model' | 'gemini_model' | 'azure_deployment'; hint: string }[] = [
    { provider: 'Anthropic', field: 'anthropic_model', hint: 'claude-opus-5-5' },
    { provider: 'OpenAI', field: 'openai_model', hint: 'The OpenAI model to use' },
    { provider: 'Gemini', field: 'gemini_model', hint: 'The Gemini model to use' },
    { provider: 'AzureOpenAI', field: 'azure_deployment', hint: 'The name your IT team gave the deployment' },
  ];

  const ENGINES: { value: TranscriptionEngine; label: string; description: string }[] = [
    { value: 'Whisper', label: 'Built in', description: 'Whisper, inside Cadenze. Separates you from the call.' },
    { value: 'MacWhisper', label: 'MacWhisper', description: 'Uses your MacWhisper app, and also tells speakers apart.' },
  ];
  let macWhisper = $state<MacWhisperStatus | null>(null);

  let fluidVoice = $state<FluidVoiceStatus | null>(null);
  // Asks the saved port; a changed port is checked after Save.
  async function loadFluidVoice() {
    fluidVoice = null;
    fluidVoice = await api.fluidVoiceStatus().catch(() => ({ running: false, version: null }));
  }

  // Asking `mw` can open MacWhisper, so only when that engine is chosen.
  async function loadMacWhisper() {
    if (form?.transcription.engine !== 'MacWhisper') return;
    macWhisper = null;
    macWhisper = await api.macWhisperStatus().catch(() => ({ installed: false, version: null, model: null }));
  }

  let sampleBusy = $state(false);
  async function addSample() {
    sampleBusy = true;
    try {
      const r = await api.generateSampleData();
      await nav.refresh();
      toast.success(`Added ${r.customers} sample customers with ${r.meetings} meetings`);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      sampleBusy = false;
    }
  }

  async function loadModels() {
    models = await api.listWhisperModels();
  }

  async function saveKey(p: Provider) {
    try {
      await api.setAiKey(p, keyDraft[p] ?? '');
      keyDraft[p] = '';
      keys = await api.aiKeyStatus();
      toast.success(`${PROVIDERS.find((x) => x.value === p)!.label} key ${keys?.[p] ? 'saved in the Keychain' : 'removed'}`);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  async function downloadModel(id: string) {
    try {
      await api.downloadWhisperModel(id);
      await loadModels();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  let backingUp = $state(false);
  let restoring = $state<BackupInfo | null>(null);
  let restoreOpen = $state(false);

  const SCHEDULES = [
    { hours: 0, label: 'Off' },
    { hours: 4, label: 'Every 4 hours' },
    { hours: 12, label: 'Every 12 hours' },
    { hours: 24, label: 'Daily' },
    { hours: 168, label: 'Weekly' },
  ];
  const REASONS: Record<string, string> = {
    manual: 'Manual',
    scheduled: 'Scheduled',
    'meeting-stop': 'Meeting stopped',
    'app-close': 'App closed',
    'before-import': 'Before import',
    'before-restore': 'Before restore',
  };

  async function loadBackups() {
    backups = await api.listBackups();
  }

  async function addTarget() {
    const dir = await pickFolder();
    if (dir && form && !form.backup.targets.includes(dir)) form.backup.targets = [...form.backup.targets, dir];
  }

  async function backupNow() {
    backingUp = true;
    try {
      // Back up to what's on screen: save first so new folders are used.
      if (form) form = await api.saveSettings($state.snapshot(form));
      const out = await api.backupNow();
      toast.success(`Backed up to ${out.written.length} folder${out.written.length === 1 ? '' : 's'}`);
      for (const e of out.errors) toast.error(e);
      await loadBackups();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      backingUp = false;
    }
  }

  onDestroy(() => clearInterval(modelTimer));

  async function restore() {
    if (!restoring) return;
    await api.restoreBackup(restoring.path);
    toast.success('Restore staged; Cadenze is restarting');
  }

  onMount(async () => {
    modelTimer = setInterval(() => {
      if (models.some((m) => m.download?.state === 'Running')) void loadModels();
    }, 800);
    try {
      void loadBackups();
      void loadModels();
      void api.aiKeyStatus().then((k) => (keys = k));
      [form, hasPassword] = await Promise.all([api.getSettings(), api.hasSmtpPassword()]);
      void loadMacWhisper();
      void loadFluidVoice();
      void updates.loadVersion();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  });

  /** Updates need the real app; the E2E bridge runs the UI in a browser. */
  const inApp = !import.meta.env.VITE_E2E_BRIDGE;

  const PORTS: Record<SmtpSecurity, number> = { StartTls: 587, Tls: 465, None: 25 };

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!form) return;
    if (!isValidEmail(form.sender_email)) return toast.error(`${form.sender_email} is not a valid email`);
    busy = true;
    try {
      form = await api.saveSettings($state.snapshot(form));
      company.name = form.company_name;
      company.defaultDueTime = form.tasks.default_due_time || '09:00';
      if (password) {
        await api.setSmtpPassword(password);
        password = '';
        hasPassword = true;
      }
      toast.success('Settings saved');
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      busy = false;
    }
  }

  async function forgetPassword() {
    try {
      await api.setSmtpPassword('');
      hasPassword = false;
      toast.success('Password removed from the keychain');
    } catch (err) {
      toast.error(errorMessage(err));
    }
  }
</script>

<div class="page max-w-3xl">
  <PageHeader title="Settings" />
  {#if form}
    <form class="space-y-6" onsubmit={save} novalidate>
      <section class="card space-y-4">
        <h2 class="card-title">You</h2>
        <p class="-mt-2 text-xs text-muted">Used as the sender of minutes emails and drafts.</p>
        <div>
          <label class="label" for="set-company">Your company</label>
          <input id="set-company" class="input" bind:value={form.company_name} autocomplete="organization" placeholder="Internal" />
          <p class="mt-1 text-xs text-muted">Names your side of the meeting in contacts, roll call and the minutes. Left empty, it reads “Internal”.</p>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label" for="set-name">Name</label>
            <input id="set-name" class="input" bind:value={form.sender_name} autocomplete="name" />
          </div>
          <div>
            <label class="label" for="set-email">Email</label>
            <input id="set-email" type="email" class="input" bind:value={form.sender_email} autocomplete="email" />
          </div>
        </div>
      </section>

      <section class="card space-y-4">
        <h2 class="card-title">Minutes email</h2>
        <p class="-mt-2 text-xs text-muted">Placeholders: {'{customer}'} {'{series}'} {'{title}'} {'{date}'}</p>
        <div>
          <label class="label" for="set-subject">Subject</label>
          <input id="set-subject" class="input" bind:value={form.subject_template} />
        </div>
        <div>
          <label class="label" for="set-body">Message</label>
          <textarea id="set-body" class="input min-h-32" bind:value={form.body_template}></textarea>
        </div>
        <div>
          <label class="label" for="set-app">Mail app for drafts</label>
          <input id="set-app" class="input" bind:value={form.mail_app} placeholder="System default" />
          <p class="mt-1.5 text-xs text-subtle">"Open a draft" writes an email with the PDF attached and opens it here, ready to review and send. Outlook opens it as an editable draft.</p>
        </div>
      </section>

      <section class="card space-y-4">
        <h2 class="card-title">SMTP (optional)</h2>
        <p class="-mt-2 text-xs text-muted">To send directly from Cadenze. Many corporate Microsoft 365 tenants block SMTP sign-in; if so, use the Outlook draft instead. The password is stored in the macOS Keychain, never in Cadenze's files.</p>
        <div class="grid grid-cols-[1fr_7rem_10rem] gap-3">
          <div>
            <label class="label" for="set-host">Server</label>
            <input id="set-host" class="input" bind:value={form.smtp.host} placeholder="smtp.example.com" autocomplete="off" />
          </div>
          <div>
            <label class="label" for="set-port">Port</label>
            <input id="set-port" type="number" min="1" max="65535" class="input" bind:value={form.smtp.port} />
          </div>
          <div>
            <label class="label" for="set-sec">Security</label>
            <select
              id="set-sec"
              class="input"
              bind:value={form.smtp.security}
              onchange={() => form && (form.smtp.port = PORTS[form.smtp.security])}
            >
              <option value="StartTls">STARTTLS</option>
              <option value="Tls">TLS</option>
              <option value="None">None</option>
            </select>
          </div>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label" for="set-user">Username</label>
            <input id="set-user" class="input" bind:value={form.smtp.username} autocomplete="off" />
          </div>
          <div>
            <label class="label" for="set-pass">Password {#if hasPassword}<span class="font-normal text-success">· saved in Keychain</span>{/if}</label>
            <input id="set-pass" type="password" class="input" bind:value={password} placeholder={hasPassword ? 'Leave empty to keep' : ''} autocomplete="new-password" />
          </div>
        </div>
        {#if hasPassword}
          <button type="button" class="text-xs text-danger hover:underline" onclick={forgetPassword}>Remove saved password</button>
        {/if}
      </section>

      <section class="card space-y-4" aria-labelledby="ai-heading">
        <h2 id="ai-heading" class="card-title">AI summaries</h2>
        <p class="-mt-2 text-xs text-muted">Nothing is sent to a provider until you press Summarize on a meeting's Minutes page, and you choose the provider each time. API keys are stored only in the macOS Keychain.</p>
        <div class="w-64">
          <label class="label" for="set-provider">Preselected provider</label>
          <select id="set-provider" class="input" bind:value={form.ai.default_provider}>
            {#each PROVIDERS as p (p.value)}<option value={p.value}>{p.label}</option>{/each}
          </select>
        </div>
        <div class="divide-y divide-line rounded-xl border border-line">
          {#each MODEL_FIELDS as f (f.provider)}
            {@const info = PROVIDERS.find((p) => p.value === f.provider)!}
            <div class="grid grid-cols-[8rem_1fr_1fr] items-end gap-3 p-3">
              <div class="pb-2 text-sm font-medium">
                {info.label}
                {#if info.cloud}<div class="text-xs font-normal {keys?.[f.provider] ? 'text-success' : 'text-subtle'}">{keys?.[f.provider] ? '✓ key saved' : 'no key'}</div>{/if}
              </div>
              <div>
                <label class="label" for="model-{f.provider}">{f.provider === 'AzureOpenAI' ? 'Deployment name' : 'Model'}</label>
                <input id="model-{f.provider}" class="input font-mono text-xs" bind:value={form.ai[f.field]} placeholder={f.hint} autocomplete="off" />
              </div>
              {#if info.cloud}
                <div class="flex gap-2">
                  <div class="flex-1">
                    <label class="label" for="key-{f.provider}">API key</label>
                    <input id="key-{f.provider}" type="password" class="input" bind:value={keyDraft[f.provider]} placeholder={keys?.[f.provider] ? 'Saved; enter to replace' : ''} autocomplete="off" />
                  </div>
                  <button type="button" class="btn self-end" onclick={() => saveKey(f.provider)}>{keyDraft[f.provider] ? 'Save key' : keys?.[f.provider] ? 'Remove' : 'Save key'}</button>
                </div>
              {/if}
              {#if f.provider === 'AzureOpenAI'}
                <div class="col-span-3">
                  <label class="label" for="set-azure-endpoint">Endpoint</label>
                  <input id="set-azure-endpoint" class="input font-mono text-xs" bind:value={form.ai.azure_endpoint} placeholder="https://your-resource.openai.azure.com" autocomplete="off" />
                </div>
              {/if}
            </div>
          {/each}
          <OllamaRow id="Ollama" label="Ollama" urlId="set-ollama-url" bind:url={form.ai.ollama_url} bind:model={form.ai.ollama_model} />
          <OllamaRow
            id="OllamaRemote"
            label="Ollama (remote)"
            urlId="set-ollama-remote-url"
            remote
            bind:url={form.ai.ollama_remote_url}
            bind:model={form.ai.ollama_remote_model}
            bind:name={form.ai.ollama_remote_name}
          />
        </div>
        <div>
          <div class="flex items-center justify-between">
            <label class="label" for="set-prompt">Summary prompt</label>
            <button type="button" class="text-xs text-accent hover:underline" onclick={() => form && (form.ai.prompt_template = '')}>Reset to default</button>
          </div>
          <textarea id="set-prompt" class="input min-h-48 font-mono text-xs" bind:value={form.ai.prompt_template} placeholder="Leave empty and save to restore the default"></textarea>
          <p class="mt-1.5 text-xs text-subtle">Placeholders: {PLACEHOLDERS}</p>
        </div>
        <div>
          <div class="flex items-center justify-between">
            <label class="label" for="set-ask-prompt">Chat question prompt</label>
            <button type="button" class="text-xs text-accent hover:underline" onclick={() => form && (form.ai.ask_template = '')}>Reset to default</button>
          </div>
          <textarea id="set-ask-prompt" class="input min-h-40 font-mono text-xs" bind:value={form.ai.ask_template} placeholder="Leave empty and save to restore the default"></textarea>
          <p class="mt-1.5 text-xs text-subtle">
            Used when you ask a question in Chat. Placeholders: {ASK_PLACEHOLDERS}. Only the passages search finds are sent, never whole meetings.
          </p>
        </div>
      </section>

      <section class="card space-y-3" aria-labelledby="tasks-heading">
        <h2 id="tasks-heading" class="card-title">Tasks</h2>
        <div class="max-w-xs">
          <label class="label" for="set-due-time">Default due time</label>
          <input id="set-due-time" type="time" class="input" bind:value={form.tasks.default_due_time} />
          <p class="mt-1.5 text-xs text-subtle">A due date set without a time gets this one. A task is shown as Delayed once its due time passes.</p>
        </div>
      </section>

      <section class="card space-y-3" aria-labelledby="mtg-heading">
        <h2 id="mtg-heading" class="card-title">Meetings left running</h2>
        <p class="-mt-1 text-xs text-muted">If a running meeting has no typing, clicks or recorded sound for a while (say, a laptop lid was closed), the app asks "Still in the meeting?" and then stops it, ending it when the activity stopped.</p>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label" for="set-idle">Ask after (minutes idle, 0 = never)</label>
            <input id="set-idle" type="number" min="0" max="600" class="input" bind:value={form.meeting.idle_minutes} />
          </div>
          <div>
            <label class="label" for="set-countdown">Then stop after (minutes)</label>
            <input id="set-countdown" type="number" min="1" max="60" class="input" bind:value={form.meeting.countdown_minutes} />
          </div>
        </div>
      </section>

      <section class="card space-y-4" aria-labelledby="tx-heading">
        <h2 id="tx-heading" class="card-title">Transcription</h2>
        <fieldset class="grid grid-cols-2 gap-2">
          <legend class="label">Engine</legend>
          {#each ENGINES as e (e.value)}
            <label class="flex items-start gap-3 rounded-xl border p-3 text-sm {form.transcription.engine === e.value ? 'border-accent bg-accent-soft/40' : 'border-line'}">
              <input type="radio" class="mt-0.5 accent-(--accent)" name="tx-engine" value={e.value} bind:group={form.transcription.engine} onchange={loadMacWhisper} />
              <span>
                <span class="font-medium">{e.label}</span>
                <span class="block text-xs text-muted">{e.description}</span>
              </span>
            </label>
          {/each}
        </fieldset>
        {#if form.transcription.engine === 'MacWhisper'}
          <div class="rounded-xl border border-line p-3 text-sm" role="status">
            {#if !macWhisper}
              <span class="text-muted">Checking MacWhisper…</span>
            {:else if macWhisper.installed}
              <span class="text-success">✓ {macWhisper.version ?? 'MacWhisper'}</span>
              {#if macWhisper.model}<span class="text-muted"> · model: {macWhisper.model}</span>{/if}
            {:else}
              <span class="text-danger">MacWhisper wasn't found. Install or update it, or use the built-in engine.</span>
            {/if}
            <p class="mt-1 text-xs text-muted">Cadenze still records; MacWhisper makes the transcript with the model selected in its own app, and nothing is added to its history. If you select a cloud model there, audio goes to that service. With the call recorded separately, your microphone is labelled with your name and people on the call as Speaker 1, 2, 3.</p>
          </div>
        {:else}
          <p class="text-xs text-muted">Audio never leaves this Mac. Each model downloads once.</p>
          <fieldset class="space-y-2">
            <legend class="sr-only">Model</legend>
            {#each models as m (m.id)}
              <label class="flex items-center gap-3 rounded-xl border p-3 text-sm {form.transcription.model === m.id ? 'border-accent bg-accent-soft/40' : 'border-line'}">
                <input type="radio" class="accent-(--accent)" name="tx-model" value={m.id} bind:group={form.transcription.model} />
                <span class="min-w-0 flex-1">
                  <span class="font-medium">{m.id}</span> <span class="text-xs text-subtle">{m.size_mb} MB</span>
                  <span class="block text-xs text-muted">{m.description}</span>
                </span>
                {#if m.downloaded}
                  <span class="text-xs text-success">✓ Downloaded</span>
                {:else if m.download?.state === 'Running'}
                  <span class="text-xs text-muted tabular-nums">{Math.round(m.download.progress)}%</span>
                  <button type="button" class="btn py-0.5 text-xs" onclick={() => api.cancelModelDownload(m.id).then(loadModels)}>Cancel</button>
                {:else}
                  <button type="button" class="btn py-0.5 text-xs" onclick={() => downloadModel(m.id)}>Download</button>
                {/if}
              </label>
            {/each}
          </fieldset>
        {/if}
        <div class="rounded-xl border border-line p-3 text-sm">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="min-w-0">
              <p class="font-medium">FluidVoice</p>
              <p class="text-xs" role="status">
                {#if !fluidVoice}
                  <span class="text-muted">Checking FluidVoice…</span>
                {:else if fluidVoice.running}
                  <span class="text-success">✓ FluidVoice {fluidVoice.version ?? ''} is answering</span>
                {:else}
                  <span class="text-danger">Not answering. Open FluidVoice and turn on its Local API, or check the port.</span>
                {/if}
              </p>
            </div>
            <div class="flex items-center gap-2">
              <label for="set-fluid-port" class="text-xs text-muted">Local API port</label>
              <input id="set-fluid-port" type="number" min="1" max="65535" class="input w-24 py-1" bind:value={form.transcription.fluidvoice_port} />
              <button type="button" class="btn py-1 text-xs" onclick={loadFluidVoice}>Check</button>
            </div>
          </div>
          <p class="mt-2 text-xs text-muted">Record the call with FluidVoice's meeting recorder (FluidMeet), then use <span class="font-medium">From FluidVoice</span> on the meeting's Transcript to bring in its transcript, with speaker names and times. Cadenze only talks to FluidVoice on this Mac (127.0.0.1). Save after changing the port.</p>
        </div>
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" class="size-4 accent-(--accent)" bind:checked={form.transcription.auto_after_stop} />
          Transcribe automatically when a recorded meeting stops
        </label>
        <label class="flex items-start gap-2 text-sm">
          <input type="checkbox" class="mt-0.5 size-4 accent-(--accent)" bind:checked={form.transcription.capture_system_audio} />
          <span>
            Also record the call (what this Mac plays), so the transcript labels you and the other side
            <span class="block text-xs text-muted">Teams, Zoom and Webex remote voices, without a loopback driver. macOS asks once for Screen &amp; System Audio Recording permission; only sound is kept.</span>
          </span>
        </label>
      </section>

      <section class="card space-y-3" aria-labelledby="sample-heading">
        <h2 id="sample-heading" class="card-title">Sample data</h2>
        <p class="-mt-1 text-xs text-muted">Adds two fictional customers (Northwind Logistics and Contoso Health) with meetings, tasks and decisions, to try things out or demo the app. Delete the customers to remove them.</p>
        <button type="button" class="btn" onclick={addSample} disabled={sampleBusy}>{sampleBusy ? 'Adding…' : 'Add sample customers'}</button>
      </section>

      <SyncSettings />

      <section class="card space-y-4" aria-labelledby="backup-heading">
        <h2 id="backup-heading" class="card-title">Backups</h2>
        <p class="-mt-2 text-xs text-muted">A consistent snapshot of the database plus your PDFs, zipped into each folder below: local, Dropbox, iCloud Drive, OneDrive or a NAS. Backups also run before every import.</p>
        <div>
          <span class="label">Folders</span>
          {#if form.backup.targets.length === 0}
            <p class="text-sm text-muted">None chosen: backups go to the <span class="font-mono text-xs">backups</span> folder next to your data.</p>
          {/if}
          <ul class="space-y-1.5">
            {#each form.backup.targets as t, i (t)}
              <li class="flex items-center gap-2 rounded-lg border border-line px-3 py-1.5 text-sm">
                <span class="min-w-0 flex-1 truncate font-mono text-xs" title={t}>{t}</span>
                <button type="button" class="text-xs text-danger hover:underline" aria-label="Remove {t}" onclick={() => form && (form.backup.targets = form.backup.targets.filter((_, j) => j !== i))}>Remove</button>
              </li>
            {/each}
          </ul>
          <button type="button" class="btn mt-2 py-1 text-xs" onclick={addTarget}>Add folder…</button>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label" for="set-every">Scheduled backup</label>
            <select id="set-every" class="input" bind:value={form.backup.every_hours}>
              {#each SCHEDULES as o (o.hours)}<option value={o.hours}>{o.label}</option>{/each}
            </select>
          </div>
          <div>
            <label class="label" for="set-keep">Keep per folder</label>
            <input id="set-keep" type="number" min="1" max="999" class="input" bind:value={form.backup.keep} />
          </div>
        </div>
        <div class="flex gap-6 text-sm">
          <label class="flex items-center gap-2"><input type="checkbox" class="size-4 accent-(--accent)" bind:checked={form.backup.on_stop} /> When a meeting stops</label>
          <label class="flex items-center gap-2"><input type="checkbox" class="size-4 accent-(--accent)" bind:checked={form.backup.on_close} /> When the app closes</label>
        </div>
        <div class="flex items-center gap-2 border-t border-line pt-4">
          <button type="button" class="btn" onclick={backupNow} disabled={backingUp}>{backingUp ? 'Backing up…' : 'Back up now'}</button>
          <span class="text-xs text-subtle">{backups.length ? `Last: ${formatDateTime(backups[0]!.created_at)}` : 'No backups yet'}</span>
        </div>
        {#if backups.length}
          <div>
            <h3 class="label">Restore</h3>
            <ul class="max-h-64 divide-y divide-line overflow-y-auto rounded-xl border border-line" aria-label="Backups">
              {#each backups as b (b.path)}
                <li class="flex items-center gap-3 px-3 py-2 text-sm">
                  <span class="w-48 shrink-0">{formatDateTime(b.created_at)}</span>
                  <span class="w-32 shrink-0 text-muted">{REASONS[b.reason] ?? b.reason}</span>
                  <span class="min-w-0 flex-1 truncate font-mono text-[11px] text-subtle" title={b.target}>{b.target}</span>
                  <span class="text-xs text-subtle tabular-nums">{formatBytes(b.size)}</span>
                  <button type="button" class="btn py-0.5 text-xs" onclick={() => { restoring = b; restoreOpen = true; }}>Restore…</button>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </section>

      <section class="card space-y-3" aria-labelledby="upd-heading">
        <h2 id="upd-heading" class="card-title">Updates</h2>
        <p class="-mt-1 text-xs text-muted">
          {#if inApp}You're on Cadenze {updates.current || '…'}.{/if}
          New versions come from Cadenze's GitHub releases and are checked against Cadenze's signing key before they install. Checking sends no data about you or your meetings.
        </p>
        <label class="flex items-center gap-2 text-sm">
          <input id="set-updates" type="checkbox" class="size-4 accent-(--accent)" bind:checked={form.check_updates} />
          Check for updates when Cadenze starts
        </label>
        <div class="flex flex-wrap items-center gap-3">
          <button type="button" class="btn" onclick={() => updates.check(true)} disabled={!inApp || updates.status === 'checking' || updates.status === 'installing'}>
            {updates.status === 'checking' ? 'Checking…' : 'Check now'}
          </button>
          <span class="text-xs text-muted" role="status">
            {#if updates.status === 'current'}You have the latest version.
            {:else if updates.status === 'available'}Cadenze {updates.version} is available.
              <button type="button" class="font-medium text-accent hover:underline" onclick={() => updates.install()}>Update and restart</button>
            {:else if updates.status === 'installing'}Installing {updates.version}…
            {:else if updates.status === 'error'}Couldn't check: {updates.error}
            {/if}
          </span>
        </div>
      </section>

      <section class="card space-y-3">
        <h2 class="card-title">Handoff</h2>
        <p class="-mt-1 text-xs text-muted">To hand a series or customer to a colleague, use Export… on its page. To take one over, import the .cadenze file they send you.</p>
        <button type="button" class="btn" onclick={() => (palette.importOpen = true)}>Import a Cadenze bundle…</button>
      </section>

      <div class="flex justify-end">
        <button class="btn btn-primary" disabled={busy}>{busy ? 'Saving…' : 'Save settings'}</button>
      </div>
    </form>
  {/if}
</div>

<ConfirmDialog
  bind:open={restoreOpen}
  title="Restore this backup?"
  description="Your current data is backed up first, then Cadenze restarts with the backup from {restoring ? formatDateTime(restoring.created_at) : ''}. The replaced files are kept in a 'replaced-…' folder next to your data."
  confirmLabel="Restore and restart"
  onconfirm={restore}
/>
