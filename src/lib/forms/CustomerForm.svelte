<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { errorMessage, type Customer } from '../types';
  import { isValidShortCode, normalizeShortCode, suggestShortCode } from '../validation';

  interface Props {
    open: boolean;
    customer?: Customer | null;
    onsaved: (c: Customer) => void;
  }
  let { open = $bindable(), customer = null, onsaved }: Props = $props();

  let name = $state('');
  let shortCode = $state('');
  let notes = $state('');
  // Keep suggesting a code from the name until the user types one themselves.
  let codeTouched = $state(false);
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    name = customer?.name ?? '';
    shortCode = customer?.short_code ?? '';
    notes = customer?.notes ?? '';
    codeTouched = !!customer;
    error = '';
  });

  function onName() {
    if (!codeTouched) shortCode = suggestShortCode(name);
  }

  async function save() {
    if (!name.trim()) return void (error = 'Name is required');
    if (!isValidShortCode(shortCode)) {
      return void (error = 'Short code must be 2 to 10 letters or digits (e.g. ACME)');
    }
    busy = true;
    error = '';
    try {
      const input = { name, short_code: shortCode, notes };
      const saved = customer
        ? await api.updateCustomer(customer.id, input)
        : await api.createCustomer(input);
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
  title={customer ? 'Edit customer' : 'New customer'}
  submitLabel={customer ? 'Save' : 'Create customer'}
  {busy}
  {error}
  onsubmit={save}
>
  <div>
    <label class="label" for="cust-name">Name</label>
    <input id="cust-name" class="input" bind:value={name} oninput={onName} placeholder="Acme Logistics" autocomplete="off" />
  </div>
  <div>
    <label class="label" for="cust-code">Short code</label>
    <input
      id="cust-code"
      class="input w-40 font-mono tracking-wider uppercase"
      bind:value={shortCode}
      oninput={() => {
        codeTouched = true;
        shortCode = normalizeShortCode(shortCode);
      }}
      placeholder="ACME"
      autocomplete="off"
      aria-describedby="cust-code-help"
    />
    <p id="cust-code-help" class="mt-1.5 text-xs text-subtle">
      Used in task IDs, e.g. <span class="font-mono">{shortCode || 'ACME'}-0042</span>.
    </p>
  </div>
  <div>
    <label class="label" for="cust-notes">Notes</label>
    <textarea id="cust-notes" class="input min-h-24" bind:value={notes} placeholder="Account context, renewal dates, anything useful"></textarea>
  </div>
</Modal>
