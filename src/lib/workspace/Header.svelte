<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import Icon from '../components/Icon.svelte';
  import PeopleForm from '../forms/PeopleForm.svelte';
  import { api } from '../api';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, type Contact, type SeriesContact, type SeriesDistribution } from '../types';
  import type { WorkspaceState } from './state.svelte';

  interface Props {
    w: WorkspaceState;
    chatOpen: boolean;
    onchat: () => void;
    onedit: () => void;
    ondelete: () => void;
  }
  let { w, chatOpen, onchat, onedit, ondelete }: Props = $props();

  let now = $state(Date.now());
  const tick = setInterval(() => (now = Date.now()), 1000);
  // Recording level and time, polled while the meeting runs.
  const poll = setInterval(() => {
    if (w.running) void w.refreshRecording();
  }, 300);
  onMount(() => void w.refreshRecording());
  onDestroy(() => {
    clearInterval(tick);
    clearInterval(poll);
  });
  const recTime = $derived.by(() => {
    const s = Math.floor(w.recording?.seconds ?? 0);
    return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
  });

  const m = $derived(w.ws!.meeting);
  const elapsed = $derived.by(() => {
    if (!m.started_at) return null;
    const end = m.ended_at ? Date.parse(m.ended_at) : now;
    const s = Math.max(0, Math.floor((end - Date.parse(m.started_at)) / 1000));
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
  });
  const present = $derived(w.ws!.roll_call.filter((r) => r.present).length);

  // Who's in the meeting (its series' people) and who gets the minutes,
  // editable right here rather than on the series page.
  let peopleOpen = $state(false);
  let people = $state<{ contacts: Contact[]; stakeholders: SeriesContact[]; distribution: SeriesDistribution[] }>({
    contacts: [],
    stakeholders: [],
    distribution: [],
  });
  async function openPeople() {
    const seriesId = w.ws!.series.id;
    try {
      const [contacts, stakeholders, distribution] = await Promise.all([
        api.listContacts(w.ws!.customer.id),
        api.listStakeholders(seriesId),
        api.listDistribution(seriesId),
      ]);
      people = { contacts, stakeholders, distribution };
      peopleOpen = true;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
</script>

{#snippet meter(label: string, level: number)}
  <span class="flex items-center gap-1">
    <span class="w-6 text-right font-medium">{label}</span>
    <span class="h-1.5 w-10 overflow-hidden rounded-full bg-danger/20">
      <span class="block h-full bg-danger transition-[width] duration-100" style="width: {Math.min(100, level * 400)}%"></span>
    </span>
  </span>
{/snippet}

<header class="border-b border-line bg-surface/70 px-8 pt-5 pb-4 backdrop-blur">
  <div class="mb-1 flex items-center gap-1 text-xs text-subtle">
    <button class="rounded px-1 hover:text-fg" onclick={() => nav.go({ kind: 'customer', customerId: w.ws!.customer.id })}>{w.ws!.customer.name}</button>
    <span aria-hidden="true">/</span>
    <button class="rounded px-1 hover:text-fg" onclick={() => nav.go({ kind: 'series', seriesId: w.ws!.series.id })} title={w.ws!.series.one_off ? 'People, teams and goals for this meeting' : undefined}>
      {w.ws!.series.one_off ? 'One-off meeting' : w.ws!.series.name}
    </button>
  </div>
  <div class="flex items-center gap-6">
    <div class="min-w-0 flex-1">
      <h1 class="truncate text-xl font-semibold tracking-tight">{m.title}</h1>
      <div class="mt-1 flex flex-wrap items-center gap-2.5 text-sm text-muted">
        <span class="inline-flex items-center gap-1.5"><Icon name="clock" size={14} />{formatDateTime(m.scheduled_at)}</span>
        <Badge status={m.status} />
        {#if w.elsewhere}
          <span class="inline-flex items-center gap-1 rounded-full bg-sky-500/12 px-2 py-0.5 text-xs font-medium text-sky-700 dark:text-sky-300" title="Started on another of your Macs. Changes you make here sync to it.">
            <Icon name="sync" size={12} /> Running on another Mac
          </span>
        {/if}
        {#if m.started_at}
          <button class="rounded px-1 hover:text-fg" onclick={() => (w.rollCallOpen = !w.rollCallOpen)} title="Roll call (R)">
            <Icon name="contacts" size={14} class="inline" /> {present} of {w.ws!.roll_call.length} present
          </button>
        {/if}
      </div>
    </div>

    <div class="flex items-center gap-3">
      {#if elapsed}
        <span class="font-mono text-2xl font-medium tabular-nums {w.running ? 'text-fg' : 'text-muted'}" aria-label="Elapsed time" role="timer">
          {elapsed}
        </span>
      {/if}
      {#if w.isRecording}
        <button
          class="btn border-danger/40 bg-danger-soft py-2 text-danger"
          aria-pressed="true"
          aria-label="Recording {recTime}{w.recording?.system ? ', you and the call' : ''}. Stop recording"
          title="Stop recording (the meeting keeps running)"
          onclick={() => w.toggleRecording()}
        >
          <span class="rec-dot size-2.5 rounded-full bg-danger" aria-hidden="true"></span>
          <span class="font-semibold">REC</span>
          <span class="font-mono tabular-nums">{recTime}</span>
          {#if w.recording?.system}
            <!-- Two meters: your mic and the call (system audio). -->
            <span class="flex flex-col gap-0.5 text-[10px] leading-none" aria-hidden="true">
              {@render meter('You', w.recording.level)}
              {@render meter('Call', w.recording.system_level)}
            </span>
          {:else}
            <span class="h-2 w-10 overflow-hidden rounded-full bg-danger/20" aria-hidden="true">
              <span class="block h-full bg-danger transition-[width] duration-100" style="width: {Math.min(100, (w.recording?.level ?? 0) * 400)}%"></span>
            </span>
          {/if}
        </button>
      {:else}
        <button
          class="btn py-2"
          aria-pressed="false"
          disabled={!w.running || w.elsewhere}
          title={w.elsewhere ? 'Recording happens on the Mac running the meeting' : w.running ? 'Record this meeting (audio stays on this Mac)' : 'Start the meeting to record'}
          onclick={() => w.toggleRecording()}
        >
          <span class="size-2.5 rounded-full border-2 border-danger" aria-hidden="true"></span> Record
        </button>
      {/if}
      {#if w.running}
        <button class="btn btn-danger px-5 py-2 text-[15px]" onclick={() => w.stop()} title={w.elsewhere ? 'Stops it on every Mac' : undefined}>
          <span class="size-2.5 rounded-sm bg-current" aria-hidden="true"></span> Stop
        </button>
      {:else}
        <button class="btn {m.status === 'Completed' ? '' : 'btn-primary'} px-5 py-2 text-[15px]" onclick={() => w.start()}>
          <span class="size-0 border-y-[6px] border-l-[9px] border-y-transparent border-l-current" aria-hidden="true"></span>
          {m.status === 'Completed' ? 'Resume' : 'Start'}
        </button>
      {/if}
      <button
        class="btn py-2 {m.status === 'Completed' ? 'btn-primary' : ''}"
        onclick={() => nav.go({ kind: 'report', meetingId: m.id })}
        title="Review, generate and send the minutes"
      >
        <Icon name="file" size={15} /> Minutes
      </button>
      <button
        class="btn py-2"
        onclick={openPeople}
        title={w.ws!.series.one_off ? 'Who is in this meeting and who gets the minutes' : 'Who is in this series and who gets the minutes'}
      >
        <Icon name="contacts" size={15} /> People
      </button>
      <button class="btn py-2 {chatOpen ? 'border-accent/40 bg-accent-soft' : ''}" onclick={onchat} aria-pressed={chatOpen} title="Search tasks, notes, decisions and transcripts (/)">
        <Icon name="search" size={15} /> Chat
      </button>
      <button class="btn btn-ghost btn-icon" aria-label="Edit meeting" title="Edit meeting" onclick={onedit}><Icon name="pencil" /></button>
      <button class="btn btn-ghost btn-icon text-danger" aria-label="Delete meeting" title="Delete meeting" onclick={ondelete}><Icon name="trash" /></button>
    </div>
  </div>
</header>

<PeopleForm
  bind:open={peopleOpen}
  seriesId={w.ws!.series.id}
  contacts={people.contacts}
  stakeholders={people.stakeholders}
  distribution={people.distribution}
  oneOff={w.ws!.series.one_off}
  onsaved={async () => {
    toast.success('People updated');
    await w.load();
  }}
/>

<style>
  .rec-dot {
    animation: rec 1.2s ease-in-out infinite;
  }
  @keyframes rec {
    50% {
      opacity: 0.25;
    }
  }
</style>
