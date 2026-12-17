<script lang="ts">
  import { sideLabel } from '../company.svelte';
  import { onMount } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ContactForm from '../forms/ContactForm.svelte';
  import { api } from '../api';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, TEAMS, type Contact, type Customer, type Team } from '../types';

  let { customerId }: { customerId: string } = $props();

  let customer = $state<Customer | null>(null);
  let contacts = $state<Contact[]>([]);
  let query = $state('');
  let formOpen = $state(false);
  let editing = $state<Contact | null>(null);
  let newTeam = $state<Team>('Customer');
  // Whether "New" creates a shared contact rather than one for this customer.
  let newShared = $state(false);
  let deleting = $state<Contact | null>(null);
  let confirmOpen = $state(false);
  let sharing = $state<Contact | null>(null);
  let shareOpen = $state(false);

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return contacts;
    return contacts.filter((c) =>
      [c.full_name, c.title, c.organization, c.email].some((f) => f.toLowerCase().includes(q)),
    );
  });
  const shared = $derived(filtered.filter((c) => c.customer_id === null));
  const groups = $derived(
    TEAMS.map((team) => ({ team, people: filtered.filter((c) => c.customer_id !== null && c.team === team) })),
  );

  async function load() {
    try {
      [customer, contacts] = await Promise.all([api.getCustomer(customerId), api.listContacts(customerId)]);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  onMount(load);

  function openNew(team: Team, isShared = false) {
    editing = null;
    newTeam = team;
    newShared = isShared;
    formOpen = true;
  }

  function openEdit(c: Contact) {
    editing = c;
    formOpen = true;
  }

  async function remove() {
    if (!deleting) return;
    await api.deleteContact(deleting.id);
    toast.success(`${deleting.full_name} removed`);
    await Promise.all([load(), nav.refresh()]);
  }

  async function share() {
    if (!sharing) return;
    const c = await api.shareContact(sharing.id);
    toast.success(`${c.full_name} is now shared with all customers`);
    await Promise.all([load(), nav.refresh()]);
  }
</script>

{#snippet table(people: Contact[])}
  <div class="overflow-hidden rounded-2xl border border-line bg-surface">
    <table class="w-full text-sm">
      <thead class="sr-only">
        <tr><th>Name</th><th>Organization</th><th>Email</th><th>Phone</th><th>Actions</th></tr>
      </thead>
      <tbody class="divide-y divide-line">
        {#each people as c (c.id)}
          <tr class="group hover:bg-surface-2/50">
            <td class="px-4 py-2.5">
              <div class="flex items-center gap-2 font-medium">
                {c.full_name}
                {#if c.customer_id === null}<Badge team={c.team} />{/if}
              </div>
              <div class="text-xs text-muted">{c.title || '—'}</div>
            </td>
            <td class="px-4 py-2.5 text-muted">{c.organization}</td>
            <td class="px-4 py-2.5">
              {#if c.email}<span class="inline-flex items-center gap-1.5 text-muted"><Icon name="mail" size={13} />{c.email}</span>{/if}
            </td>
            <td class="px-4 py-2.5">
              {#if c.phone}<span class="inline-flex items-center gap-1.5 text-muted"><Icon name="phone" size={13} />{c.phone}</span>{/if}
            </td>
            <td class="w-32 px-3 py-2.5 text-right whitespace-nowrap">
              {#if c.customer_id !== null && c.team !== 'Customer'}
                <button
                  class="btn btn-ghost btn-icon"
                  aria-label="Share {c.full_name} with all customers"
                  title="Share with all customers"
                  onclick={() => {
                    sharing = c;
                    shareOpen = true;
                  }}
                >
                  <Icon name="contacts" />
                </button>
              {/if}
              <button class="btn btn-ghost btn-icon" aria-label="Edit {c.full_name}" onclick={() => openEdit(c)}>
                <Icon name="pencil" />
              </button>
              <button
                class="btn btn-ghost btn-icon text-danger"
                aria-label="Remove {c.full_name}"
                onclick={() => {
                  deleting = c;
                  confirmOpen = true;
                }}
              >
                <Icon name="trash" />
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/snippet}

{#if customer}
  <div class="page">
    <PageHeader title="Contacts">
      {#snippet subtitle()}
        <span>{customer?.name}</span>
      {/snippet}
      {#snippet actions()}
        <button class="btn btn-primary" onclick={() => openNew('Customer')}><Icon name="plus" /> New contact</button>
      {/snippet}
    </PageHeader>

    <div class="relative mb-6 max-w-sm">
      <Icon name="search" class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-subtle" />
      <input class="input pl-9" placeholder="Filter by name, title, company or email" aria-label="Filter contacts" bind:value={query} />
    </div>

    <div class="space-y-6">
      <section aria-labelledby="shared-heading">
        <div class="mb-2 flex items-center justify-between">
          <h2 id="shared-heading" class="flex items-center gap-2 text-sm font-semibold">
            <Icon name="contacts" size={15} /> Shared with all customers
            <span class="text-muted tabular-nums">{shared.length}</span>
          </h2>
          <button class="btn btn-ghost py-1 text-xs" onclick={() => openNew('Internal', true)}>
            <Icon name="plus" size={13} /> New shared contact
          </button>
        </div>
        {#if shared.length}
          {@render table(shared)}
        {:else}
          <p class="rounded-2xl border border-dashed border-line px-4 py-3 text-sm text-subtle">
            {query ? 'No matches' : 'Add yourself and your account manager here once; they show up for every customer.'}
          </p>
        {/if}
      </section>

      {#each groups as g (g.team)}
        <section>
          <div class="mb-2 flex items-center justify-between">
            <h2 class="flex items-center gap-2 text-sm font-semibold">
              <Badge team={g.team} /> <span class="text-muted tabular-nums">{g.people.length}</span>
            </h2>
            <button class="btn btn-ghost py-1 text-xs" onclick={() => openNew(g.team)}>
              <Icon name="plus" size={13} /> Add {g.team === 'Internal' ? sideLabel(g.team) : g.team.toLowerCase()} contact
            </button>
          </div>
          {#if g.people.length}
            {@render table(g.people)}
          {:else}
            <p class="rounded-2xl border border-dashed border-line px-4 py-3 text-sm text-subtle">
              {query ? 'No matches' : 'None yet'}
            </p>
          {/if}
        </section>
      {/each}
    </div>
  </div>

  <ContactForm
    bind:open={formOpen}
    customerId={editing || !newShared ? customerId : null}
    contact={editing}
    defaultTeam={newTeam}
    onsaved={async (c) => {
      toast.success(`${c.full_name} saved`);
      await Promise.all([load(), nav.refresh()]);
    }}
  />
  <ConfirmDialog
    bind:open={confirmOpen}
    title="Remove {deleting?.full_name}?"
    description={deleting?.customer_id === null
      ? 'This is a shared contact: they will be removed for every customer and from every series they are in.'
      : 'They will also be removed from every series of this customer.'}
    confirmLabel="Remove"
    onconfirm={remove}
  />
  <ConfirmDialog
    bind:open={shareOpen}
    title="Share {sharing?.full_name} with all customers?"
    description="They will show on every customer's Contacts page. Copies of the same person (same email) under other customers are merged into this one, keeping their meeting history."
    confirmLabel="Share"
    danger={false}
    onconfirm={share}
  />
{/if}
