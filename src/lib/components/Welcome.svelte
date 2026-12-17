<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { company } from '../company.svelte';
  import { palette } from '../palette.svelte';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, type Settings } from '../types';
  import { isValidEmail } from '../validation';
  import markDark from '../../assets/brand/mark-dark.svg';
  import markLight from '../../assets/brand/mark-light.svg';
  import Icon from './Icon.svelte';

  interface Props {
    onnewcustomer: () => void;
  }
  let { onnewcustomer }: Props = $props();

  // First run: who you are (for the minutes and transcripts), then how to start.
  let settings = $state<Settings | null>(null);
  let name = $state('');
  let email = $state('');
  let companyName = $state('');
  let saved = $state(false);
  let busy = $state(false);

  onMount(async () => {
    settings = await api.getSettings();
    name = settings.sender_name;
    email = settings.sender_email;
    companyName = settings.company_name;
    saved = !!name && !!email;
  });

  async function saveMe(e: SubmitEvent) {
    e.preventDefault();
    if (!settings) return;
    if (!name.trim()) return toast.error('Enter your name');
    if (!isValidEmail(email)) return toast.error(`${email || 'That'} is not a valid email`);
    try {
      settings = await api.saveSettings({
        ...$state.snapshot(settings),
        sender_name: name.trim(),
        sender_email: email.trim(),
        company_name: companyName.trim(),
      });
      company.name = settings.company_name;
      saved = true;
    } catch (err) {
      toast.error(errorMessage(err));
    }
  }

  async function sample() {
    busy = true;
    try {
      const s = await api.generateSampleData();
      await nav.refresh();
      toast.success(`Added ${s.customers} sample customers with ${s.meetings} meetings and ${s.tasks} tasks`);
      const nw = nav.customers.find((c) => c.short_code === 'NWND');
      const rollout = nw?.series.find((x) => x.name.startsWith('Bi-Weekly'));
      if (rollout) nav.go({ kind: 'dashboard', seriesId: rollout.id });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      busy = false;
    }
  }
</script>

<section class="mx-auto max-w-2xl space-y-5" aria-labelledby="welcome-heading">
  <div class="text-center">
    <img src={markLight} alt="" class="mx-auto mb-4 h-16 w-auto dark:hidden" />
    <img src={markDark} alt="" class="mx-auto mb-4 hidden h-16 w-auto dark:block" />
    <h2 id="welcome-heading" class="text-2xl font-semibold tracking-tight">Welcome to Cadenze</h2>
    <p class="mt-1.5 text-muted">Run customer meetings, track tasks across them, and send clean minutes. Everything stays on this computer.</p>
  </div>

  <form class="card space-y-3" onsubmit={saveMe} novalidate>
    <h3 class="card-title"><span class="grid size-5 place-items-center rounded-full bg-accent-soft text-[11px] text-accent">1</span> About you</h3>
    <p class="-mt-1 text-xs text-muted">Used as the sender of the minutes and to label your side of a transcript. You can change it in Settings.</p>
    <div class="grid grid-cols-2 gap-3">
      <div>
        <label class="label" for="welcome-name">Your name</label>
        <input id="welcome-name" class="input" bind:value={name} oninput={() => (saved = false)} autocomplete="name" />
      </div>
      <div>
        <label class="label" for="welcome-email">Your email</label>
        <input id="welcome-email" type="email" class="input" bind:value={email} oninput={() => (saved = false)} autocomplete="email" />
      </div>
      <div class="col-span-2">
        <label class="label" for="welcome-company">Your company <span class="font-normal text-subtle">(optional; names your side in contacts and minutes)</span></label>
        <input id="welcome-company" class="input" bind:value={companyName} oninput={() => (saved = false)} autocomplete="organization" />
      </div>
    </div>
    <div class="flex items-center gap-3">
      <button class="btn" type="submit" disabled={!settings}>Save</button>
      {#if saved}<span class="text-xs text-success" role="status">✓ Saved</span>{/if}
    </div>
  </form>

  <div class="card space-y-3">
    <h3 class="card-title"><span class="grid size-5 place-items-center rounded-full bg-accent-soft text-[11px] text-accent">2</span> Start</h3>
    <div class="grid grid-cols-3 gap-3">
      <button class="flex flex-col items-start justify-start rounded-xl border border-line p-4 text-left hover:border-accent hover:bg-accent-soft/40 disabled:opacity-60" onclick={sample} disabled={busy}>
        <Icon name="dashboard" size={18} class="mb-2 text-accent" />
        <div class="text-sm font-medium">{busy ? 'Adding…' : 'Explore with sample data'}</div>
        <div class="mt-1 text-xs text-muted">Two fictional customers with meetings, tasks and decisions. Delete them when you're done.</div>
      </button>
      <button class="flex flex-col items-start justify-start rounded-xl border border-line p-4 text-left hover:border-accent hover:bg-accent-soft/40" onclick={onnewcustomer}>
        <Icon name="customer" size={18} class="mb-2 text-accent" />
        <div class="text-sm font-medium">Add your first customer</div>
        <div class="mt-1 text-xs text-muted">Then its contacts and a meeting series.</div>
      </button>
      <button class="flex flex-col items-start justify-start rounded-xl border border-line p-4 text-left hover:border-accent hover:bg-accent-soft/40" onclick={() => (palette.importOpen = true)}>
        <Icon name="series" size={18} class="mb-2 text-accent" />
        <div class="text-sm font-medium">Import a Cadenze bundle</div>
        <div class="mt-1 text-xs text-muted">Take over a series a colleague exported.</div>
      </button>
    </div>
  </div>

  <ul class="space-y-1.5 px-1 text-xs text-muted">
    <li><span class="kbd">⌘K</span> opens the command palette; <span class="kbd">?</span> lists every shortcut.</li>
    <li>Recording is optional: the first time, macOS asks for microphone (and, for the call side, screen &amp; system audio) permission.</li>
    <li>AI summaries are optional and run only when you press Summarize: locally with Ollama, or with a cloud provider you choose.</li>
  </ul>
</section>
