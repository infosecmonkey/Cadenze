<script lang="ts">
  import { onMount } from 'svelte';
  import { fade } from 'svelte/transition';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import HelpOverlay from './lib/components/HelpOverlay.svelte';
  import HelpPanel from './lib/components/HelpPanel.svelte';
  import { help } from './lib/help.svelte';
  import IdleGuard from './lib/components/IdleGuard.svelte';
  import BundleImportDialog from './lib/import/BundleImportDialog.svelte';
  import Modal from './lib/components/Modal.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import Toaster from './lib/components/Toaster.svelte';
  import UpdateBanner from './lib/components/UpdateBanner.svelte';
  import CustomerForm from './lib/forms/CustomerForm.svelte';
  import { api } from './lib/api';
  import { company } from './lib/company.svelte';
  import { formatDateTime } from './lib/format';
  import { isPlainShortcut } from './lib/keys';
  import { palette } from './lib/palette.svelte';
  import { nav, toast } from './lib/state.svelte';
  import { errorMessage, type Meeting } from './lib/types';
  import { routeKey } from './lib/tree';
  import { updates } from './lib/updater.svelte';
  import ContactsView from './lib/views/ContactsView.svelte';
  import CustomerView from './lib/views/CustomerView.svelte';
  import DashboardView from './lib/views/DashboardView.svelte';
  import HomeView from './lib/views/HomeView.svelte';
  import MeetingsView from './lib/views/MeetingsView.svelte';
  import MeetingView from './lib/views/MeetingView.svelte';
  import ReportView from './lib/views/ReportView.svelte';
  import SettingsView from './lib/views/SettingsView.svelte';
  import SeriesView from './lib/views/SeriesView.svelte';

  let newCustomerOpen = $state(false);
  const openNewCustomer = () => (newCustomerOpen = true);

  // A meeting that was running when the app last closed.
  let interrupted = $state<Meeting | null>(null);
  let resumeOpen = $state(false);

  onMount(() => {
    void nav.refresh();
    void company.load();
    api
      .getSettings()
      .then((s) => {
        if (s.check_updates) void updates.check(false);
      })
      .catch(() => {});
    api
      .listAutoStopped()
      .then((list) => {
        interrupted = list[0] ?? null;
        resumeOpen = !!interrupted;
      })
      .catch(() => {});
  });

  async function resume() {
    if (!interrupted) return;
    const id = interrupted.id;
    try {
      await api.startMeeting(id);
      interrupted = null;
      resumeOpen = false;
      await nav.refresh();
      nav.go({ kind: 'meeting', meetingId: id });
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  // Closing the prompt any other way keeps the meeting stopped.
  $effect(() => {
    if (!resumeOpen && interrupted) {
      const id = interrupted.id;
      interrupted = null;
      void api.dismissAutoStop(id).catch(() => {});
    }
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'F1' || ((e.metaKey || e.ctrlKey) && (e.key === '?' || (e.shiftKey && e.key === '/')))) {
      e.preventDefault();
      palette.helpOpen = false;
      help.toggle();
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      palette.helpOpen = false;
      palette.open = !palette.open;
    } else if (e.key === '?' && isPlainShortcut(e)) {
      e.preventDefault();
      palette.helpOpen = true;
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="flex h-full">
  <Sidebar onnewcustomer={openNewCustomer} />
  <main class="min-w-0 flex-1 overflow-y-auto">
    {#key routeKey(nav.route)}
      <div class="h-full" in:fade={{ duration: 120 }}>
        {#if nav.route.kind === 'home'}
          <HomeView onnewcustomer={openNewCustomer} />
        {:else if nav.route.kind === 'customer'}
          <CustomerView customerId={nav.route.customerId} />
        {:else if nav.route.kind === 'contacts'}
          <ContactsView customerId={nav.route.customerId} />
        {:else if nav.route.kind === 'series'}
          <SeriesView seriesId={nav.route.seriesId} />
        {:else if nav.route.kind === 'dashboard'}
          <DashboardView seriesId={nav.route.seriesId} />
        {:else if nav.route.kind === 'meetings'}
          <MeetingsView seriesId={nav.route.seriesId} />
        {:else if nav.route.kind === 'meeting'}
          <MeetingView meetingId={nav.route.meetingId} />
        {:else if nav.route.kind === 'report'}
          <ReportView meetingId={nav.route.meetingId} />
        {:else if nav.route.kind === 'settings'}
          <SettingsView />
        {/if}
      </div>
    {/key}
  </main>
  {#if help.open}<HelpPanel />{/if}
</div>

<CustomerForm
  bind:open={newCustomerOpen}
  onsaved={async (c) => {
    await nav.refresh();
    nav.go({ kind: 'customer', customerId: c.id });
  }}
/>
<CommandPalette onnewcustomer={openNewCustomer} />
<HelpOverlay />
<BundleImportDialog bind:open={palette.importOpen} />
{#if interrupted}
  <Modal
    bind:open={resumeOpen}
    title="Resume your meeting?"
    description="“{interrupted.title}” was still running when Cadenze closed, so it was stopped at {formatDateTime(interrupted.ended_at ?? interrupted.updated_at)}."
    submitLabel="Resume meeting"
    onsubmit={resume}
  />
{/if}
<IdleGuard />
<UpdateBanner />
<Toaster />
