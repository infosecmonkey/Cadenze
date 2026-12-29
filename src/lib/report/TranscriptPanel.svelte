<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { api } from '../api';
  import { Autosave } from '../autosave.svelte';
  import Icon from '../components/Icon.svelte';
  import { nav, toast } from '../state.svelte';
  import { transcriptOffset } from '../search';
  import { formatDateTime } from '../format';
  import { errorMessage, type FluidVoiceRecording, type Job, type Meeting, type TranscriptionEngine, type Voice, type VoiceSample, type WhisperModel } from '../types';

  interface Props {
    meeting: Meeting;
    /** The model chosen in Settings → Transcription. */
    modelId: string;
    engine: TranscriptionEngine;
    /** Suggested names for voices: the roll call first. */
    people: string[];
    onchange: (m: Meeting) => void;
  }
  let { meeting, modelId, engine, people, onchange }: Props = $props();

  const save = new Autosave();
  // svelte-ignore state_referenced_locally
  let text = $state(meeting.transcript ?? '');
  // Recordings don't sync: one made on another Mac isn't here to play or transcribe.
  let audioHere = $state(true);
  $effect(() => {
    if (meeting.audio_path) api.recordingHere(meeting.id).then((h) => (audioHere = h), () => {});
  });
  const audio = $derived(!!meeting.audio_path && audioHere);
  let job = $state<Job | null>(null);
  let model = $state<WhisperModel | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;

  const running = $derived(job?.state === 'Running');
  // Who's who: real names for the voices in the transcript.
  let voices = $state<Voice[]>([]);
  let names = $state<Record<string, string>>({});
  let applying = $state(false);
  const unmatched = $derived(voices.filter((v) => v.unmatched).length);
  const named = $derived(voices.filter((v) => names[v.label]?.trim()).length);
  // Merge two voices by giving one the other's label.
  const suggestions = $derived([...new Set([...people, ...voices.map((v) => v.label)])]);

  // One sample plays at a time; pressing it again stops it.
  let playing = $state<string | null>(null);
  let player: { audio: HTMLAudioElement; url: string } | null = null;

  function stopPlaying() {
    if (player) {
      player.audio.pause();
      URL.revokeObjectURL(player.url);
    }
    player = null;
    playing = null;
  }
  onDestroy(stopPlaying);

  async function play(key: string, sample: VoiceSample) {
    const same = playing === key;
    stopPlaying();
    if (same || sample.start === null) return;
    playing = key;
    try {
      const bytes = await api.recordingClip(meeting.id, Math.max(0, sample.start - 0.3), sample.seconds + 0.3);
      if (playing !== key) return; // another sample was pressed meanwhile
      const url = URL.createObjectURL(new Blob([bytes.slice()], { type: 'audio/wav' }));
      const audio = new Audio(url);
      audio.onended = stopPlaying;
      player = { audio, url };
      await audio.play();
    } catch (e) {
      stopPlaying();
      toast.error(errorMessage(e));
    }
  }

  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

  async function loadVoices() {
    voices = await api.transcriptVoices(text).catch(() => []);
  }

  async function applyNames() {
    applying = true;
    try {
      await save.flush();
      const renames = voices.map((v) => ({ from: v.label, to: names[v.label] ?? '' })).filter((r) => r.to.trim());
      const m = await api.renameSpeakers(meeting.id, renames);
      text = m.transcript ?? '';
      names = {};
      onchange(m);
      await loadVoices();
      toast.success(m.ai_summary ? 'Names applied. Summarize again to use them.' : 'Names applied');
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      applying = false;
    }
  }

  const macWhisper = $derived(engine === 'MacWhisper');
  const downloading = $derived(model?.download?.state === 'Running');

  async function refresh() {
    const [j, models] = await Promise.all([api.transcriptionStatus(meeting.id), api.listWhisperModels()]);
    const wasRunning = job?.state === 'Running';
    job = j;
    model = models.find((m) => m.id === modelId) ?? null;
    if (wasRunning && j?.state === 'Done') {
      const m = await api.getMeeting(meeting.id);
      text = m.transcript ?? '';
      onchange(m);
      await loadVoices();
      toast.success('Transcript ready');
    }
    if (wasRunning && j?.state === 'Failed') toast.error(j.message ?? 'Transcription failed');
  }

  let area: HTMLTextAreaElement | undefined = $state();

  // Opened from a search result: put the cursor on that passage.
  async function showPending() {
    const p = nav.pendingTranscript;
    nav.pendingTranscript = null;
    if (!p || !text) return;
    await tick();
    if (!area) return;
    const start = transcriptOffset(text, p.at, p.term);
    const end = text.indexOf('\n', start);
    area.scrollIntoView({ block: 'center' });
    area.focus({ preventScroll: true });
    area.setSelectionRange(start, end < 0 ? text.length : end);
    const lineHeight = parseFloat(getComputedStyle(area).lineHeight) || 20;
    const line = text.slice(0, start).split('\n').length - 1;
    area.scrollTop = Math.max(0, line * lineHeight - area.clientHeight / 3);
  }

  onMount(() => {
    void showPending();
    void refresh();
    void loadVoices();
    // Poll only while something is in progress.
    timer = setInterval(() => {
      if (job?.state === 'Running' || model?.download?.state === 'Running') void refresh();
    }, 800);
  });
  onDestroy(() => clearInterval(timer));

  async function transcribe() {
    try {
      await api.transcribeMeeting(meeting.id);
      await refresh();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  async function download() {
    try {
      await api.downloadWhisperModel(modelId);
      await refresh();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  // FluidVoice: import a FluidMeet recording's transcript, speakers included.
  let fluid = $state<{ list: FluidVoiceRecording[] | null; chosen: string; busy: boolean; error: string } | null>(null);
  const fluidChosen = $derived(fluid?.list?.find((r) => r.id === fluid?.chosen) ?? null);

  async function openFluid() {
    fluid = { list: null, chosen: '', busy: false, error: '' };
    try {
      const list = await api.fluidVoiceRecordings(meeting.id);
      if (!fluid) return;
      const ready = list.filter((r) => r.transcriptIsComplete);
      // Best match first; only preselect one that overlaps this meeting.
      fluid = { ...fluid, list, chosen: ready.find((r) => r.overlapSeconds > 0)?.id ?? '' };
    } catch (e) {
      if (fluid) fluid = { ...fluid, list: [], error: errorMessage(e) };
    }
  }

  async function importFluid() {
    if (!fluid || !fluidChosen) return;
    fluid.busy = true;
    try {
      await save.flush();
      const m = await api.importFluidVoice(meeting.id, $state.snapshot(fluidChosen));
      text = m.transcript ?? '';
      onchange(m);
      fluid = null;
      await loadVoices();
      toast.success(m.ai_summary ? 'Transcript imported. Summarize again to use it.' : 'Transcript imported from FluidVoice');
    } catch (e) {
      if (fluid) fluid = { ...fluid, busy: false, error: errorMessage(e) };
    }
  }

  const minutes = (s: number) => (s < 60 ? `${Math.round(s)} s` : `${Math.round(s / 60)} min`);

  function edit() {
    const value = text;
    save.schedule(async () => {
      onchange(await api.setTranscript(meeting.id, value || null));
      await loadVoices();
    });
  }
</script>

<section class="card" aria-labelledby="transcript-heading">
  <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
    <h2 id="transcript-heading" class="card-title">
      Transcript
      {#if audio}<span class="chip">Recorded</span>{:else if meeting.audio_path}<span class="chip" title="Recordings stay on the Mac that made them; the transcript syncs">Recorded on another Mac</span>{/if}
    </h2>
    <div class="flex items-center gap-2">
      {#if !running && !fluid}
        <button class="btn py-1 text-xs {text || audio ? '' : 'btn-primary'}" onclick={openFluid}>From FluidVoice</button>
      {/if}
      <span class="text-xs text-subtle" aria-live="polite">{save.state === 'saved' ? 'Saved' : save.state === 'saving' ? 'Saving…' : ''}</span>
      {#if audio}
        <button class="btn py-1 text-xs" onclick={() => api.revealRecording(meeting.id).catch((e) => toast.error(errorMessage(e)))}>Show recording in Finder</button>
        {#if !running && (macWhisper || model?.downloaded)}
          <button class="btn py-1 text-xs {text ? '' : 'btn-primary'}" onclick={transcribe} title={text ? 'Replaces the text below' : ''}>
            {text ? 'Transcribe again' : 'Transcribe'}
          </button>
        {/if}
      {/if}
    </div>
  </div>

  {#if fluid}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="mb-3 space-y-3 rounded-xl border border-line bg-surface-2 p-3 text-sm"
      role="group"
      aria-labelledby="fluid-heading"
      onkeydown={(e) => {
        if (e.key === 'Escape' && !fluid?.busy) {
          e.stopPropagation();
          fluid = null;
        }
      }}
    >
      <p id="fluid-heading" class="font-medium">Import from FluidVoice</p>
      {#if fluid.list === null}
        <p class="text-muted" role="status">Asking FluidVoice for its meeting recordings…</p>
      {:else if fluid.list.length === 0 && !fluid.error}
        <p class="text-muted">FluidVoice has no meeting recordings yet. Record the call with FluidMeet, then come back here.</p>
      {:else if fluid.list.length}
        <fieldset class="max-h-64 space-y-1 overflow-y-auto">
          <legend class="sr-only">Recording</legend>
          {#each fluid.list as r, i (r.id)}
            <label class="flex items-start gap-3 rounded-lg border p-2 {fluid.chosen === r.id ? 'border-accent bg-accent-soft/40' : 'border-line bg-surface'} {r.transcriptIsComplete ? '' : 'opacity-60'}">
              <!-- svelte-ignore a11y_autofocus -->
              <input type="radio" class="mt-0.5 accent-(--accent)" name="fluid-recording" value={r.id} bind:group={fluid.chosen} disabled={!r.transcriptIsComplete || fluid.busy} autofocus={fluid.chosen ? fluid.chosen === r.id : i === 0} />
              <span class="min-w-0 flex-1">
                <span class="font-medium">{r.title || 'Untitled recording'}</span>
                {#if r.overlapSeconds > 0}<span class="chip ml-1">Matches this meeting</span>{/if}
                <span class="block text-xs text-muted">
                  {r.startedAt ? formatDateTime(r.startedAt) : 'No start time'} · {minutes(r.durationSeconds)}{r.transcriptIsComplete ? '' : ' · still transcribing in FluidVoice'}
                </span>
              </span>
            </label>
          {/each}
        </fieldset>
      {/if}
      {#if fluid.error}<p class="text-danger" role="alert">{fluid.error}</p>{/if}
      <p class="text-xs text-muted">
        Brings in FluidVoice's transcript with its speaker names and times. Your own voice is labelled as you; anyone FluidVoice couldn't name shows up in Who's who.
        {#if text}It replaces the transcript below.{/if}
      </p>
      <div class="flex gap-2">
        <button class="btn btn-primary py-1 text-xs" onclick={importFluid} disabled={!fluidChosen || fluid.busy}>
          {fluid.busy ? 'Importing…' : text ? 'Replace transcript' : 'Import transcript'}
        </button>
        <button class="btn py-1 text-xs" onclick={() => (fluid = null)} disabled={fluid.busy}>Cancel</button>
        {#if fluid.error && fluid.list?.length === 0}
          <button class="btn py-1 text-xs" onclick={openFluid}>Try again</button>
        {/if}
      </div>
    </div>
  {/if}

  {#if running}
    <div class="mb-3 flex items-center gap-3 text-sm" role="status">
      <span class="text-muted">{macWhisper ? 'Transcribing with MacWhisper…' : 'Transcribing on this Mac…'} {Math.round(job?.progress ?? 0)}%</span>
      <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-2">
        <div class="h-full rounded-full bg-accent transition-[width]" style="width: {job?.progress ?? 0}%"></div>
      </div>
      <button class="btn py-0.5 text-xs" onclick={() => api.cancelTranscription(meeting.id).then(refresh)}>Cancel</button>
    </div>
  {:else if job?.state === 'Failed'}
    <p class="mb-3 text-sm text-danger" role="alert">{job.message}</p>
  {/if}

  {#if !macWhisper && audio && model && !model.downloaded}
    <div class="mb-3 rounded-xl border border-line bg-surface-2 p-3 text-sm">
      {#if downloading}
        <div class="flex items-center gap-3" role="status">
          <span class="text-muted">Downloading the {model.id} model… {Math.round(model.download?.progress ?? 0)}%</span>
          <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-surface">
            <div class="h-full rounded-full bg-accent" style="width: {model.download?.progress ?? 0}%"></div>
          </div>
          <button class="btn py-0.5 text-xs" onclick={() => api.cancelModelDownload(modelId).then(refresh)}>Cancel</button>
        </div>
      {:else}
        <p class="mb-2">Transcription runs on this Mac and needs the <span class="font-medium">{model.id}</span> speech model ({model.size_mb} MB, downloaded once).</p>
        <button class="btn btn-primary py-1 text-xs" onclick={download}>Download model</button>
        {#if model.download?.state === 'Failed'}<p class="mt-2 text-xs text-danger">{model.download.message}</p>{/if}
      {/if}
    </div>
  {/if}

  {#if voices.length}
    <details class="mb-3 rounded-xl border border-line" open={unmatched > 0}>
      <summary class="cursor-pointer px-3 py-2 text-sm font-medium">
        Who's who
        <span class="font-normal text-muted">· {unmatched ? `${unmatched} of ${voices.length} still to match` : 'all matched'}</span>
      </summary>
      <div class="space-y-3 border-t border-line p-3">
        <p class="text-xs text-muted">Press ▶ to hear a voice. Names here go into the transcript, so the summary can say who said what. Give two voices the same name to merge them. MacWhisper's numbers can change from meeting to meeting.</p>
        <datalist id="voice-people">
          {#each suggestions as p (p)}<option value={p}></option>{/each}
        </datalist>
        {#each voices as v (v.label)}
          <div class="grid grid-cols-[1fr_13rem] items-start gap-3">
            <div class="min-w-0 text-sm">
              <span class="font-medium">{v.label}</span>
              <span class="text-xs text-subtle">· {v.lines} {v.lines === 1 ? 'line' : 'lines'}</span>
              {#each v.samples as sample, i (i)}
                {@const key = `${v.label}:${i}`}
                <div class="mt-0.5 flex items-center gap-1.5">
                  {#if audio && sample.start !== null}
                    <button
                      class="grid size-5 shrink-0 place-items-center rounded-full border border-line text-muted hover:border-accent hover:text-accent {playing === key ? 'border-accent text-accent' : ''}"
                      aria-label="{playing === key ? 'Stop' : 'Play'} {v.label} at {clock(sample.start)}"
                      aria-pressed={playing === key}
                      title={clock(sample.start)}
                      onclick={() => play(key, sample)}
                    >
                      <Icon name={playing === key ? 'stop' : 'play'} size={11} />
                    </button>
                  {/if}
                  <p class="min-w-0 truncate text-xs text-muted" title={sample.text}>"{sample.text}"</p>
                </div>
              {/each}
            </div>
            <input class="input py-1 text-sm" list="voice-people" aria-label="Name for {v.label}" placeholder={v.unmatched ? 'Who is this?' : 'Change name'} bind:value={names[v.label]} disabled={running} autocomplete="off" onkeydown={(e) => {
              if (e.key === 'Enter' && named) {
                e.preventDefault();
                void applyNames();
              }
            }} />
          </div>
        {/each}
        <button class="btn btn-primary py-1 text-xs" onclick={applyNames} disabled={!named || applying || running}>{applying ? 'Applying…' : 'Apply names'}</button>
      </div>
    </details>
  {/if}

  <textarea
    bind:this={area}
    class="input min-h-40 resize-y font-mono text-[13px]"
    aria-label="Transcript"
    bind:value={text}
    oninput={edit}
    onblur={() => save.flush()}
    disabled={running}
    placeholder={audio
      ? 'Transcribe the recording, or paste a transcript here.'
      : 'No recording. Import one from FluidVoice, turn on Record during a meeting, or paste a transcript here.'}
  ></textarea>
</section>
