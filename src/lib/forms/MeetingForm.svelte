<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import OwnerSelect from './OwnerSelect.svelte';
  import { api } from '../api';
  import { fromLocalInput, nextHour, toLocalInput } from '../format';
  import { errorMessage, type Contact, type Meeting, type MeetingSeries } from '../types';

  interface Props {
    open: boolean;
    /** The meeting's series; leave out with `customerId` for a new one-off meeting. */
    series?: MeetingSeries | null;
    customerId?: string;
    meeting?: Meeting | null;
    onsaved: (m: Meeting) => void;
  }
  let { open = $bindable(), series = null, customerId = '', meeting = null, onsaved }: Props = $props();
  let owner = $state<string | null>(null);
  let contacts = $state<Contact[]>([]);
  /** A one-off meeting: new (no series yet) or one being edited. */
  const oneOff = $derived(!series || series.one_off);
  const seriesOwner = $derived(series && !series.one_off ? contacts.find((c) => c.id === series.owner_contact_id)?.full_name : undefined);

  let title = $state('');
  let when = $state('');
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    title = meeting?.title ?? '';
    when = toLocalInput(meeting?.scheduled_at ?? nextHour());
    owner = meeting?.owner_contact_id ?? null;
    error = '';
    void api.listContacts(series?.customer_id ?? customerId).then((c) => (contacts = c)).catch(() => (contacts = []));
  });

  async function save() {
    const scheduled_at = fromLocalInput(when);
    if (!scheduled_at) return void (error = 'Pick a date and time');
    if (oneOff && !title.trim()) return void (error = 'Give the meeting a title');
    busy = true;
    error = '';
    try {
      const input = { title, scheduled_at, owner_contact_id: owner };
      const saved = meeting
        ? await api.updateMeeting(meeting.id, input)
        : series
          ? await api.createMeeting(series.id, input)
          : await api.createOneOff(customerId, input);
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
  title={meeting ? 'Edit meeting' : oneOff ? 'New one-off meeting' : 'New meeting'}
  submitLabel={meeting ? 'Save' : 'Schedule meeting'}
  {busy}
  {error}
  onsubmit={save}
>
  <div>
    <label class="label" for="mtg-when">Date and time</label>
    <input id="mtg-when" type="datetime-local" class="input" bind:value={when} />
  </div>
  <div>
    <label class="label" for="mtg-title">Title</label>
    <input id="mtg-title" class="input" bind:value={title} placeholder={oneOff ? 'Firewall design workshop' : series?.name} autocomplete="off" />
    {#if oneOff}
      {#if !meeting}<p class="mt-1.5 text-xs text-subtle">A single meeting, not part of a series. You can make it a series later.</p>{/if}
    {:else}
      <p class="mt-1.5 text-xs text-subtle">Leave blank to use the series name.</p>
    {/if}
  </div>
  <OwnerSelect
    id="mtg-owner"
    label="Owner (who runs this meeting)"
    {contacts}
    bind:value={owner}
    noneLabel={oneOff ? 'None' : seriesOwner ? `Series owner (${seriesOwner})` : 'Series owner (none set)'}
  />
</Modal>
