<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import Modal from './Modal.svelte';
  import { api } from '../api';
  import { nav, toast } from '../state.svelte';
  import { errorMessage } from '../types';

  // A meeting left running (a lid closed, nobody pressed Stop) gets asked
  // "Still in the meeting?" after a stretch with no typing, clicks or recorded
  // sound, then stops by itself, ending when the activity did.

  /** A gap this long between ticks means the Mac was asleep. */
  const SLEEP_GAP = 60_000;
  /** A recording level above this counts as people talking. */
  const LOUD = 0.03;

  let lastActivity = Date.now();
  let lastTick = Date.now();
  let ticks = 0;
  let idleMinutes = 60;
  let countdownMinutes = 5;
  let settingsAt = 0;
  let prompt = $state<{ meetingId: string; title: string; idleSince: number; deadline: number } | null>(null);
  let open = $state(false);
  let now = $state(Date.now());
  let stopping = false;

  const running = $derived(
    nav.customers.flatMap((c) => c.series.flatMap((s) => s.meetings)).find((m) => m.status === 'InProgress' && !m.elsewhere) ?? null,
  );

  const clock = (t: number) => new Date(t).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  const left = $derived(prompt ? Math.max(0, Math.ceil((prompt.deadline - now) / 1000)) : 0);
  const idleFor = $derived(prompt ? Math.round((now - prompt.idleSince) / 60_000) : 0);

  function activity() {
    if (!prompt) lastActivity = Date.now();
  }

  function keepGoing() {
    prompt = null;
    open = false;
    lastActivity = Date.now();
  }

  async function stop(auto: boolean) {
    if (!prompt || stopping) return;
    stopping = true;
    const { meetingId, title, idleSince } = prompt;
    try {
      // End it when activity stopped; if that time is refused (say, before it
      // was resumed), end it now.
      await api.stopMeeting(meetingId, new Date(idleSince).toISOString()).catch(() => api.stopMeeting(meetingId));
      await nav.refresh();
      nav.externalStop++;
      toast.success(
        auto
          ? `Stopped “${title}”: nothing had happened since ${clock(idleSince)}, so it ends then`
          : `Stopped “${title}” as of ${clock(idleSince)}`,
      );
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      prompt = null;
      open = false;
      stopping = false;
    }
  }

  async function tick() {
    const t = Date.now();
    const slept = t - lastTick > SLEEP_GAP;
    lastTick = t;
    now = t;
    ticks++;
    const m = running;
    if (!m) {
      prompt = null;
      open = false;
      return;
    }
    if (prompt) {
      if (t >= prompt.deadline) await stop(true);
      return;
    }
    if (t - settingsAt > 60_000) {
      try {
        const s = await api.getSettings();
        idleMinutes = s.meeting.idle_minutes;
        countdownMinutes = s.meeting.countdown_minutes;
        settingsAt = t;
      } catch {
        // Keep the last known values.
      }
    }
    if (idleMinutes <= 0) return;
    // While recording, people talking counts as activity (checked every 5 s).
    if (!slept && ticks % 5 === 0) {
      try {
        const r = await api.recordingStatus();
        if (r.meeting_id === m.id && (r.level > LOUD || r.system_level > LOUD)) lastActivity = t;
      } catch {
        // No recording information: rely on typing and clicks.
      }
    }
    if (t - lastActivity >= idleMinutes * 60_000) {
      prompt = { meetingId: m.id, title: m.title, idleSince: lastActivity, deadline: t + countdownMinutes * 60_000 };
      open = true;
    }
  }

  // Closing the question (Esc) means "keep going".
  $effect(() => {
    if (!open && prompt && !stopping) keepGoing();
  });

  let timer: ReturnType<typeof setInterval> | undefined;
  const events = ['keydown', 'pointerdown', 'wheel'] as const;
  onMount(() => {
    for (const e of events) window.addEventListener(e, activity, true);
    // A check cut short (the window closing mid-request) is just skipped.
    timer = setInterval(() => void tick().catch(() => {}), 1000);
  });
  onDestroy(() => {
    for (const e of events) window.removeEventListener(e, activity, true);
    clearInterval(timer);
  });
</script>

<Modal bind:open title="Still in the meeting?" submitLabel="Keep going" onsubmit={keepGoing}>
  {#if prompt}
    <p class="text-sm">
      Nothing has happened in <span class="font-medium">{prompt.title}</span> since {clock(prompt.idleSince)}
      ({idleFor} min): no typing, clicks or recorded sound.
    </p>
    <p class="text-sm text-muted" role="timer" aria-live="off">
      It stops by itself in <span class="font-medium tabular-nums">{Math.floor(left / 60)}:{String(left % 60).padStart(2, '0')}</span>,
      ending at {clock(prompt.idleSince)}. You can resume it later with Start.
    </p>
    <button type="button" class="btn btn-danger" onclick={() => void stop(false)}>Stop now (ends at {clock(prompt.idleSince)})</button>
  {/if}
</Modal>
