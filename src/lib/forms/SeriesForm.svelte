<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import OwnerSelect from './OwnerSelect.svelte';
  import { api } from '../api';
  import { CADENCES, errorMessage, JOIN_MODES, SERIES_COLORS, seriesColor, type Contact, type JoinMode, type MeetingSeries, type SeriesInput } from '../types';

  interface Props {
    open: boolean;
    customerId: string;
    series?: MeetingSeries | null;
    /** Make `series`, a one-off meeting's, into a real series. */
    convert?: boolean;
    onsaved: (s: MeetingSeries) => void;
  }
  let { open = $bindable(), customerId, series = null, convert = false, onsaved }: Props = $props();

  let form = $state<SeriesInput>({ name: '', cadence: 'BiWeekly', goals: '', intent: '', color: null, owner_contact_id: null, default_join_mode: null });
  let contacts = $state<Contact[]>([]);
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    form = series
      ? { name: series.name, cadence: convert ? 'BiWeekly' : series.cadence, goals: series.goals, intent: series.intent, color: series.color, owner_contact_id: series.owner_contact_id, default_join_mode: series.default_join_mode }
      : { name: '', cadence: 'BiWeekly', goals: '', intent: '', color: null, owner_contact_id: null, default_join_mode: null };
    error = '';
    void api.listContacts(customerId).then((c) => (contacts = c)).catch(() => (contacts = []));
  });

  async function save() {
    if (!form.name.trim()) return void (error = 'Name is required');
    busy = true;
    error = '';
    try {
      const saved = !series
        ? await api.createSeries(customerId, form)
        : convert
          ? await api.makeSeries(series.id, form)
          : await api.updateSeries(series.id, form);
      open = false;
      onsaved(saved);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title={convert ? 'Make it a series' : series ? 'Edit series' : 'New meeting series'}
  description={convert ? 'This meeting becomes the first meeting of the series, and its open tasks carry forward to the next ones.' : undefined}
  submitLabel={convert ? 'Make it a series' : series ? 'Save' : 'Create series'}
  wide
  {busy}
  {error}
  onsubmit={save}
>
  <div class="grid grid-cols-[1fr_12rem] gap-3">
    <div>
      <label class="label" for="ser-name">Name</label>
      <input id="ser-name" class="input" bind:value={form.name} placeholder="Bi-Weekly Project Meeting" autocomplete="off" />
    </div>
    <div>
      <label class="label" for="ser-cadence">Cadence</label>
      <select id="ser-cadence" class="input" bind:value={form.cadence}>
        {#each CADENCES as c (c.value)}
          <option value={c.value}>{c.label}</option>
        {/each}
      </select>
    </div>
  </div>
  <div class="grid grid-cols-2 gap-3">
    <OwnerSelect id="ser-owner" label="Owner (who runs this series)" {contacts} bind:value={form.owner_contact_id} noneLabel="No owner" />
    <div>
      <label class="label" for="ser-join">How people usually join</label>
      <select id="ser-join" class="input" value={form.default_join_mode ?? 'Web'} onchange={(e) => (form.default_join_mode = e.currentTarget.value as JoinMode)}>
        {#each JOIN_MODES as j (j.value)}<option value={j.value}>{j.label}</option>{/each}
      </select>
    </div>
  </div>
  <fieldset>
    <legend class="label">Color <span class="font-normal text-subtle">· {SERIES_COLORS.find((c) => c.value === (form.color ?? 'red'))?.label} · in the sidebar</span></legend>
    <div class="flex flex-wrap gap-2">
      {#each SERIES_COLORS as c (c.value)}
        {@const checked = (form.color ?? 'red') === c.value}
        <label class="relative grid size-7 cursor-pointer place-items-center rounded-full ring-offset-2 ring-offset-surface has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring {checked ? 'ring-2 ring-fg/60' : ''}" style="background: {seriesColor(c.value)}" title={c.label}>
          <input type="radio" name="ser-color" class="sr-only" value={c.value} aria-label={c.label} checked={checked} onchange={() => (form.color = c.value === 'red' ? null : c.value)} />
          {#if checked}<svg viewBox="0 0 16 16" class="size-3.5 text-white" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" /></svg>{/if}
        </label>
      {/each}
    </div>
  </fieldset>
  <div>
    <label class="label" for="ser-goals">Goals <span class="font-normal text-subtle">(Markdown)</span></label>
    <textarea id="ser-goals" class="input min-h-28 font-mono text-[13px]" bind:value={form.goals} placeholder="- Complete the SD-WAN rollout by Q1"></textarea>
  </div>
  <div>
    <label class="label" for="ser-intent">Intent <span class="font-normal text-subtle">(Markdown)</span></label>
    <textarea id="ser-intent" class="input min-h-24 font-mono text-[13px]" bind:value={form.intent} placeholder="Why this series exists and what a good meeting looks like"></textarea>
  </div>
</Modal>
