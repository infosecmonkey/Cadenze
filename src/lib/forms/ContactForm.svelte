<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import { TEAM_STYLE } from '../components/Badge.svelte';
  import { api } from '../api';
  import { company, sideLabel } from '../company.svelte';
  import { errorMessage, TEAMS, type Contact, type ContactInput, type Team } from '../types';
  import { isValidEmail } from '../validation';

  interface Props {
    open: boolean;
    /** null = a shared contact, available to every customer. */
    customerId: string | null;
    contact?: Contact | null;
    defaultTeam?: Team;
    onsaved: (c: Contact) => void;
  }
  let { open = $bindable(), customerId, contact = null, defaultTeam = 'Customer', onsaved }: Props =
    $props();

  const blank = (team: Team): ContactInput => ({
    team,
    full_name: '',
    organization: '',
    title: '',
    email: '',
    phone: '',
    notes: '',
  });

  let form = $state<ContactInput>(blank('Customer'));
  const shared = $derived(contact ? contact.customer_id === null : customerId === null);
  const teams = $derived(shared ? TEAMS.filter((t) => t !== 'Customer') : TEAMS);
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    form = contact
      ? {
          team: contact.team,
          full_name: contact.full_name,
          organization: contact.organization,
          title: contact.title,
          email: contact.email,
          phone: contact.phone,
          notes: contact.notes,
        }
      : blank(shared && defaultTeam === 'Customer' ? 'Internal' : defaultTeam);
    error = '';
  });

  const orgPlaceholder = $derived(
    form.team === 'Customer'
      ? 'Defaults to the customer name'
      : form.team === 'Internal'
        ? company.name.trim() || 'Your company'
        : 'Partner company',
  );

  async function save() {
    if (!form.full_name.trim()) return void (error = 'Full name is required');
    if (!isValidEmail(form.email)) return void (error = `${form.email} is not a valid email`);
    busy = true;
    error = '';
    try {
      // Your own people belong to your company unless told otherwise.
      const input =
        form.team === 'Internal' && !form.organization.trim() && company.name.trim()
          ? { ...form, organization: company.name.trim() }
          : form;
      const saved = contact
        ? await api.updateContact(contact.id, input)
        : await api.createContact(customerId, input);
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
  title={shared ? (contact ? 'Edit shared contact' : 'New shared contact') : contact ? 'Edit contact' : 'New contact'}
  description={shared ? "Shared with every customer: shows on each customer's Contacts page and can be used in any series." : undefined}
  submitLabel={contact ? 'Save' : 'Add contact'}
  {busy}
  {error}
  onsubmit={save}
>
  <fieldset>
    <legend class="label">Side <span class="font-normal text-subtle">(whose side they're on; working groups like "Server Team" are set up on each series)</span></legend>
    <div class="flex gap-2">
      {#each teams as team (team)}
        <label
          class="flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-sm transition-colors has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring
            {form.team === team ? 'border-accent bg-accent-soft font-medium' : 'border-line hover:bg-surface-2'}"
        >
          <input type="radio" class="sr-only" name="team" value={team} bind:group={form.team} />
          <span aria-hidden="true" class="text-[10px] {TEAM_STYLE[team].fg}">{TEAM_STYLE[team].glyph}</span>
          {sideLabel(team)}
        </label>
      {/each}
    </div>
  </fieldset>
  <div class="grid grid-cols-2 gap-3">
    <div>
      <label class="label" for="ct-name">Full name</label>
      <input id="ct-name" class="input" bind:value={form.full_name} data-autofocus autocomplete="off" />
    </div>
    <div>
      <label class="label" for="ct-title">Title</label>
      <input id="ct-title" class="input" bind:value={form.title} placeholder="IT Director" autocomplete="off" />
    </div>
  </div>
  <div>
    <label class="label" for="ct-org">Organization</label>
    <input id="ct-org" class="input" bind:value={form.organization} placeholder={orgPlaceholder} autocomplete="off" />
  </div>
  <div class="grid grid-cols-2 gap-3">
    <div>
      <label class="label" for="ct-email">Email</label>
      <input id="ct-email" type="email" class="input" bind:value={form.email} autocomplete="off" />
    </div>
    <div>
      <label class="label" for="ct-phone">Phone</label>
      <input id="ct-phone" type="tel" class="input" bind:value={form.phone} autocomplete="off" />
    </div>
  </div>
  <div>
    <label class="label" for="ct-notes">Notes</label>
    <textarea id="ct-notes" class="input min-h-20" bind:value={form.notes}></textarea>
  </div>
</Modal>
