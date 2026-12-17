<script lang="ts">
  import Modal from './Modal.svelte';
  import { errorMessage } from '../types';

  interface Props {
    open: boolean;
    title: string;
    description: string;
    confirmLabel?: string;
    /** Red confirm button for destructive actions (the default). */
    danger?: boolean;
    onconfirm: () => Promise<void>;
  }
  let { open = $bindable(), title, description, confirmLabel = 'Delete', danger = true, onconfirm }: Props =
    $props();

  let busy = $state(false);
  let error = $state('');

  async function confirm() {
    busy = true;
    error = '';
    try {
      await onconfirm();
      open = false;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal bind:open {title} {description} {error} {busy} {danger} submitLabel={confirmLabel} onsubmit={confirm} />
