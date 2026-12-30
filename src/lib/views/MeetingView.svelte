<script lang="ts">
  import { syncWatch } from '../sync.svelte';
  import { onMount, tick, untrack } from 'svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import MeetingForm from '../forms/MeetingForm.svelte';
  import { api } from '../api';
  import { exportBundleTo } from '../files';
  import CsvImportDialog from '../import/CsvImportDialog.svelte';
  import { defaultFilters } from '../feed';
  import { formatDateTime } from '../format';
  import { isPlainShortcut } from '../keys';
  import { palette } from '../palette.svelte';
  import { help } from '../help.svelte';
  import { nav, toast } from '../state.svelte';
  import Feed from '../workspace/Feed.svelte';
  import FilterBar from '../workspace/FilterBar.svelte';
  import MergeDialog from '../workspace/MergeDialog.svelte';
  import ChatPanel from '../workspace/ChatPanel.svelte';
  import Header from '../workspace/Header.svelte';
  import QuickEntry from '../workspace/QuickEntry.svelte';
  import RollCall from '../workspace/RollCall.svelte';
  import { WorkspaceState } from '../workspace/state.svelte';

  let { meetingId }: { meetingId: string } = $props();

  // svelte-ignore state_referenced_locally
  const w = new WorkspaceState(meetingId);
  let editing = $state(false);
  let deleting = $state(false);
  let csvOpen = $state(false);
  let chatOpen = $state(false);

  async function closeChat() {
    chatOpen = false;
    await tick();
    document.querySelector<HTMLElement>('[aria-label="Meeting feed"]')?.focus();
  }

  onMount(async () => {
    await w.load();
    // Arrived from a task key link: show that task.
    if (nav.pendingTask && w.task(nav.pendingTask)) w.showTask(nav.pendingTask);
    nav.pendingTask = null;
    // Arrived from a search result: show that note or decision.
    if (nav.pendingItem) {
      w.selectedKey = nav.pendingItem;
      w.setExpanded(nav.pendingItem, true);
    }
    nav.pendingItem = null;
    // Start with the keyboard in the feed, wherever focus was when the meeting
    // was opened (palette, sidebar), so J / K / Enter work right away.
    await tick();
    document.querySelector<HTMLElement>('[aria-label="Meeting feed"]')?.focus();
  });

  // Stopped by the idle guard while this page was open: show it as stopped.
  // Another Mac's changes arrived: reload, unless this meeting runs here
  // (then you're the one editing it, and a reload could disturb typing).
  let seenSync = untrack(() => syncWatch.changes);
  $effect(() => {
    if (syncWatch.changes !== seenSync) {
      seenSync = syncWatch.changes;
      if ((!w.running || w.elsewhere) && !isTyping(document.activeElement)) void w.load();
    }
  });
  let seenStop = untrack(() => nav.externalStop);
  $effect(() => {
    if (nav.externalStop !== seenStop) {
      seenStop = nav.externalStop;
      void w.load();
    }
  });

  const isTyping = (t: EventTarget | null) =>
    t instanceof HTMLElement && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName));

  function onkeydown(e: KeyboardEvent) {
    if (!w.ws) return;
    if (e.key === 'Escape' && w.editing && !e.defaultPrevented && !(e.target as Element)?.closest?.('[data-editor]')) {
      w.closeEditor();
      return;
    }
    // Esc folds the open card (an editor or the entry bar take Esc first).
    if (e.key === 'Escape' && !w.editing && !e.defaultPrevented && !isTyping(e.target) && w.collapseOnEsc()) {
      e.preventDefault();
      return;
    }
    if (!isPlainShortcut(e)) return;
    if (e.key === '/') {
      e.preventDefault();
      if (chatOpen) document.querySelector<HTMLElement>('[aria-label="Search meetings"]')?.focus();
      chatOpen = true;
      return;
    }
    const k = e.key.toLowerCase();
    if (k === 'e') {
      e.preventDefault();
      if (e.shiftKey) w.toggleAllExpanded();
      else w.toggleExpanded();
      return;
    }
    const actions: Record<string, () => void> = {
      t: () => w.focusEntry('task'),
      n: () => w.focusEntry('note'),
      d: () => w.focusEntry('decision'),
      u: () => w.focusEntry('update'),
      j: () => w.move(1),
      k: () => w.move(-1),
      r: () => (w.rollCallOpen = !w.rollCallOpen),
    };
    const action = actions[k];
    if (action) {
      e.preventDefault();
      action();
    } else if (e.key === 'Enter' && e.target === document.body) {
      e.preventDefault();
      w.openSelected();
    }
  }

  // Workspace actions in the command palette while this view is open.
  $effect(() => {
    if (!w.ws) return;
    const running = w.running;
    const completed = w.ws.meeting.status === 'Completed';
    palette.contextual = [
      running
        ? { id: 'ws-stop', group: 'Meeting', label: 'Stop meeting', run: () => w.stop() }
        : { id: 'ws-start', group: 'Meeting', label: completed ? 'Resume meeting' : 'Start meeting', run: () => w.start() },
      ...(running
        ? [{ id: 'ws-record', group: 'Meeting', label: w.isRecording ? 'Stop recording' : 'Start recording', run: () => void w.toggleRecording() }]
        : []),
      { id: 'ws-chat', group: 'Meeting', label: 'Chat: search this meeting, the series or the customer', hint: '/', run: () => (chatOpen = true) },
      { id: 'ws-task', group: 'Meeting', label: 'New task', hint: 'T', run: () => w.focusEntry('task') },
      { id: 'ws-note', group: 'Meeting', label: 'New note', hint: 'N', run: () => w.focusEntry('note') },
      { id: 'ws-decision', group: 'Meeting', label: 'New decision', hint: 'D', run: () => w.focusEntry('decision') },
      { id: 'ws-update', group: 'Meeting', label: 'Add update to selected task', hint: 'U', run: () => w.focusEntry('update') },
      { id: 'ws-expand', group: 'Feed', label: 'Expand or collapse selected item', hint: 'E', run: () => w.toggleExpanded() },
      { id: 'ws-expand-all', group: 'Feed', label: w.allExpanded ? 'Collapse all items' : 'Expand all items', hint: '⇧E', run: () => w.toggleAllExpanded() },
      { id: 'ws-rollcall', group: 'Meeting', label: 'Toggle roll call', hint: 'R', run: () => (w.rollCallOpen = !w.rollCallOpen) },
      { id: 'ws-open-tasks', group: 'Filter', label: 'Show only open tasks', run: () => w.setFilters({ ...defaultFilters(), kinds: { task: true, note: false, decision: false }, statuses: ['Open', 'InProgress', 'Pending', 'Delayed'] }) },
      { id: 'ws-delayed', group: 'Filter', label: 'Show only delayed tasks', run: () => w.setFilters({ ...defaultFilters(), kinds: { task: true, note: false, decision: false }, statuses: ['Delayed'] }) },
      { id: 'ws-clear', group: 'Filter', label: 'Clear filters', run: () => w.setFilters(defaultFilters()) },
      {
        id: 'ws-merge',
        group: 'Meeting',
        label: 'Merge tasks or notes into one task',
        run: () => {
          const sel = w.selected;
          w.merging = sel?.kind === 'task' ? { into: sel.task.id, items: [] } : { into: null, items: sel?.kind === 'note' ? [sel.key] : [] };
        },
      },
      { id: 'ws-cards', group: 'Meeting', label: 'Switch between single card and multi card', run: () => w.toggleMultiCard() },
      { id: 'ws-multi', group: 'Meeting', label: 'Turn multi-task entry on or off', run: () => w.toggleMultiTask() },
      { id: 'ws-edit', group: 'Meeting', label: 'Edit meeting title, time or owner', run: () => (editing = true) },
      { id: 'ws-minutes', group: 'Meeting', label: 'Minutes: review, generate PDF, send', run: () => nav.go({ kind: 'report', meetingId }) },
      { id: 'ws-csv', group: 'Meeting', label: 'Import tasks or notes from CSV', run: () => (csvOpen = true) },
      ...(w.ws!.series.one_off
        ? [
            { id: 'ws-export', group: 'Meeting', label: 'Export this meeting (.cadenze)', run: () => exportBundleTo({ kind: 'Series', id: w.ws!.series.id }, w.ws!.series.name) },
            { id: 'ws-teams', group: 'Meeting', label: 'People and teams for this meeting', run: () => nav.go({ kind: 'series', seriesId: w.ws!.series.id }) },
            { id: 'ws-make-series', group: 'Meeting', label: 'Make it a series', run: () => nav.go({ kind: 'series', seriesId: w.ws!.series.id }) },
          ]
        : [
            { id: 'ws-export', group: 'Meeting', label: 'Export this series (.cadenze)', run: () => exportBundleTo({ kind: 'Series', id: w.ws!.series.id }, w.ws!.series.name) },
            { id: 'ws-teams', group: 'Meeting', label: 'Teams for this series (add or edit)', run: () => nav.go({ kind: 'series', seriesId: w.ws!.series.id }) },
            { id: 'ws-dashboard', group: 'Meeting', label: 'Series dashboard', run: () => nav.go({ kind: 'dashboard', seriesId: w.ws!.series.id }) },
          ]),
    ];
    return () => (palette.contextual = []);
  });

  async function remove() {
    const seriesId = w.ws!.meeting.series_id;
    const { one_off, customer_id } = w.ws!.series;
    await api.deleteMeeting(meetingId);
    await nav.refresh();
    toast.success('Meeting deleted');
    nav.go(one_off ? { kind: 'customer', customerId: customer_id } : { kind: 'meetings', seriesId });
  }

  // Help, while Chat is open, starts at Chat.
  $effect(() => {
    if (!chatOpen) return;
    help.context = { page: 'running-a-meeting', heading: 'Chat: search earlier meetings' };
    return () => (help.context = null);
  });
</script>

<svelte:window {onkeydown} />

{#if w.ws}
  <div class="flex h-full flex-col">
    <Header {w} {chatOpen} onchat={() => (chatOpen ? void closeChat() : (chatOpen = true))} onedit={() => (editing = true)} ondelete={() => (deleting = true)} />
    {#if w.rollCallOpen}
      <RollCall {w} />
    {/if}
    <FilterBar {w} />
    <div class="flex min-h-0 flex-1">
      <div class="flex min-w-0 flex-1 flex-col">
        <div class="min-h-0 flex-1 overflow-y-auto">
          <Feed {w} />
        </div>
        <QuickEntry {w} />
      </div>
      {#if chatOpen}
        <ChatPanel {w} onclose={closeChat} />
      {/if}
    </div>
  </div>

  <MeetingForm
    bind:open={editing}
    series={w.ws.series}
    meeting={w.ws.meeting}
    onsaved={async (m) => {
      w.ws!.meeting = m;
      await nav.refresh();
      toast.success('Meeting saved');
    }}
  />
  <MergeDialog {w} />
  <CsvImportDialog
    bind:open={csvOpen}
    seriesId={w.ws.series.id}
    {meetingId}
    customerId={w.ws.customer.id}
    onimported={() => void w.load()}
  />
  <ConfirmDialog
    bind:open={w.noticeOpen}
    title="Tell everyone this meeting is recorded"
    description="Before you record, let all participants know and make sure they agree. Florida and several other states require consent from everyone on the call. The recording and transcript stay on this Mac. You'll see this once per series."
    confirmLabel="Everyone knows. Start recording"
    danger={false}
    onconfirm={() => w.confirmNoticeAndRecord()}
  />
  <ConfirmDialog
    bind:open={deleting}
    title="Delete this meeting?"
    description="The meeting on {formatDateTime(w.ws.meeting.scheduled_at)} and its notes, decisions, roll call and updates will be removed. Tasks stay with the series."
    onconfirm={remove}
  />
{/if}
