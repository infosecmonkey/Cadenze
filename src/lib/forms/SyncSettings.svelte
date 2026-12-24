<script lang="ts">
  import { onMount } from 'svelte';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { formatDateTime } from '../format';
  import { toast } from '../state.svelte';
  import { syncWatch } from '../sync.svelte';
  import { errorMessage, type HeldRow } from '../types';

  // Settings → Sync: set up the first Mac, join others, and see how it's
  // going. See docs/design/sync.md.

  const st = $derived(syncWatch.status);
  let mode = $state<'none' | 'first' | 'join'>('none');
  let server = $state('');
  let code = $state('');
  let phrase = $state('');
  let busy = $state(false);
  let error = $state('');
  let held = $state<HeldRow[]>([]);
  let shownPhrase = $state('');
  let phraseOpen = $state(false);
  let offOpen = $state(false);

  const TABLE_NAMES: Record<string, string> = {
    customer: 'Customer',
    contact: 'Contact',
    meeting_series: 'Series',
    meeting: 'Meeting',
    task: 'Task',
    minutes_report: 'Minutes',
  };

  onMount(() => {
    void syncWatch.refresh().then(loadHeld);
  });

  async function loadHeld() {
    held = syncWatch.status?.enabled && syncWatch.status.held > 0 ? await api.syncHeld().catch(() => []) : [];
  }

  function choose(m: 'first' | 'join') {
    mode = m;
    error = '';
    if (!server && st?.server_url) server = st.server_url;
  }

  async function submit() {
    error = '';
    if (!server.trim() || !code.trim() || (mode === 'join' && !phrase.trim())) {
      error = mode === 'join' ? 'Enter the server address, the code and the pairing phrase.' : 'Enter the server address and the code.';
      return;
    }
    busy = true;
    try {
      if (mode === 'first') {
        shownPhrase = await api.syncSetUp(server.trim(), code.trim());
        phraseOpen = true;
      } else {
        await api.syncJoin(server.trim(), code.trim(), phrase.trim());
        toast.success('This Mac joined sync. Your data is on its way.');
      }
      mode = 'none';
      code = '';
      phrase = '';
      await syncWatch.refresh();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function syncNow() {
    busy = true;
    try {
      const r = await syncWatch.syncNow();
      if (r) {
        const got = r.applied ? `${r.applied} change${r.applied === 1 ? '' : 's'} in` : '';
        const sent = r.pushed ? `${r.pushed} out` : '';
        toast.success(got || sent ? `Synced: ${[got, sent].filter(Boolean).join(', ')}` : 'Up to date');
        for (const k of r.rekeyed) toast.success(`${k.old_key} is now ${k.new_key}: another Mac used that number first`);
        if (r.too_large.length) toast.error(`${r.too_large.length} record${r.too_large.length === 1 ? ' is' : 's are'} too large to sync (a transcript over about 1.5 MB) and stay on this Mac`);
      }
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      busy = false;
      await loadHeld();
    }
  }

  async function showPhrase() {
    try {
      shownPhrase = await api.syncPhrase();
      phraseOpen = true;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  async function copyPhrase() {
    try {
      await navigator.clipboard.writeText(shownPhrase);
      toast.success('Pairing phrase copied');
    } catch {
      toast.error('Couldn’t copy; select the phrase and copy it instead');
    }
  }

  async function turnOff() {
    await api.syncTurnOff();
    await syncWatch.refresh();
    held = [];
    toast.success('Sync is off on this Mac. Your data here stays.');
  }

  async function discard(h: HeldRow) {
    try {
      await api.syncDiscardHeld(h.table, h.row_id);
      await syncWatch.refresh();
      await loadHeld();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
</script>

<section class="card space-y-4" aria-labelledby="sync-heading">
  <h2 id="sync-heading" class="card-title">Sync</h2>
  {#if !st}
    <p class="text-sm text-muted">Loading…</p>
  {:else if st.enabled}
    <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
      <dt class="text-muted">Server</dt>
      <dd class="truncate font-mono text-xs leading-5">{st.server_url}</dd>
      <dt class="text-muted">This Mac</dt>
      <dd>{st.device_name ?? '—'}</dd>
      <dt class="text-muted">Last synced</dt>
      <dd data-testid="sync-last">{st.running ? 'Syncing now…' : st.last_sync_at ? formatDateTime(st.last_sync_at) : 'Not yet'}</dd>
      <dt class="text-muted">Waiting to send</dt>
      <dd class="tabular-nums">{st.pending}</dd>
    </dl>
    {#if st.offline}
      <p class="rounded-lg bg-surface px-3 py-2 text-sm text-muted" data-testid="sync-offline">
        Can't reach the server right now (is Tailscale connected?). Changes are kept on this Mac and go out once it's
        back.
      </p>
    {/if}
    {#if st.last_error}
      <p class="rounded-lg bg-danger-soft px-3 py-2 text-sm text-danger" role="alert">{st.last_error}</p>
    {/if}
    {#if st.last_report?.needs_update}
      <p class="rounded-lg bg-amber-500/12 px-3 py-2 text-sm text-amber-800 dark:text-amber-300">
        Another Mac runs a newer Cadenze. Update this one to get its latest changes; nothing is lost meanwhile.
      </p>
    {/if}
    {#if held.length}
      <div class="space-y-2">
        <h3 class="text-sm font-medium">Waiting to sync ({held.length})</h3>
        <p class="text-xs text-muted">
          These came from another Mac but can't be added here yet, usually because something they belong to hasn't
          arrived, or a record here already uses the same email or short code. Most sort themselves out on the next sync.
          Discarding one leaves it on the other Mac only.
        </p>
        <ul class="divide-y divide-line rounded-lg border border-line text-sm">
          {#each held as h (h.table + h.row_id)}
            <li class="flex items-center gap-3 px-3 py-2">
              <div class="min-w-0 flex-1">
                <div class="truncate"><span class="text-muted">{TABLE_NAMES[h.table] ?? h.table}:</span> {h.label ?? h.row_id}</div>
                <div class="text-xs text-subtle">{h.reason}</div>
              </div>
              <button class="btn btn-ghost py-1 text-xs" onclick={() => discard(h)}>Discard</button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    <div class="flex flex-wrap gap-2">
      <button class="btn btn-primary" disabled={busy || st.running} onclick={syncNow}>Sync now</button>
      <button class="btn" onclick={showPhrase}>Show pairing phrase</button>
      <button class="btn btn-ghost text-danger" onclick={() => (offOpen = true)}>Turn off sync…</button>
    </div>
    <p class="text-xs text-subtle">
      Syncs every minute while Cadenze is open, and when a meeting stops. Recordings stay on the Mac that made them;
      transcripts sync.
    </p>
  {:else}
    <p class="-mt-2 text-sm text-muted">
      Keep your Macs in step through your own sync server (see <span class="font-mono text-xs">sync-server/</span> in
      the Cadenze repository). Everything is encrypted on this Mac before it leaves; the server can't read it. Off until
      you set it up.
    </p>
    {#if mode === 'none'}
      <div class="flex flex-wrap gap-2">
        <button class="btn btn-primary" onclick={() => choose('first')}>Set up on this Mac</button>
        <button class="btn" onclick={() => choose('join')}>Join from another Mac</button>
      </div>
      <p class="text-xs text-subtle">
        Set up on the Mac with your data first. Then join from each of the others with the pairing phrase it shows you.
      </p>
    {:else}
      <form
        class="space-y-3"
        onsubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div>
          <label class="label" for="sync-server">Server address</label>
          <input id="sync-server" class="input font-mono text-xs" bind:value={server} placeholder="https://sync.your-tailnet.ts.net" autocomplete="off" spellcheck="false" />
        </div>
        <div>
          <label class="label" for="sync-code">One-time code</label>
          <input id="sync-code" class="input font-mono" bind:value={code} placeholder="XXXX-XXXX-XXXX" autocomplete="off" spellcheck="false" />
          <p class="mt-1.5 text-xs text-subtle">
            On the server: <span class="font-mono">sudo -u cadenze-sync cadenze-sync add-device "Name of this Mac"</span>
          </p>
        </div>
        {#if mode === 'join'}
          <div>
            <label class="label" for="sync-phrase">Pairing phrase</label>
            <textarea id="sync-phrase" class="input min-h-16 font-mono text-xs" bind:value={phrase} placeholder="From Settings → Sync on your first Mac" autocomplete="off" spellcheck="false"></textarea>
          </div>
          {#if st.local_customers > 0}
            <p class="rounded-lg bg-amber-500/12 px-3 py-2 text-sm text-amber-800 dark:text-amber-300" data-testid="sync-merge-note">
              This Mac already has {st.local_customers} customer{st.local_customers === 1 ? '' : 's'}. They'll be merged with
              what's on the server: where both have the same record, the newer edit wins. A backup is taken first.
            </p>
          {/if}
        {/if}
        {#if error}
          <p class="text-sm text-danger" role="alert">{error}</p>
        {/if}
        <div class="flex gap-2">
          <button type="submit" class="btn btn-primary" disabled={busy}>
            {busy ? 'Connecting…' : mode === 'first' ? 'Set up sync' : 'Join'}
          </button>
          <button type="button" class="btn btn-ghost" onclick={() => (mode = 'none')}>Cancel</button>
        </div>
      </form>
    {/if}
  {/if}
</section>

<Modal
  bind:open={phraseOpen}
  title="Your pairing phrase"
  description="Enter this on each of your other Macs to join them. Keep it somewhere safe, like your password manager: it unlocks your synced data."
  submitLabel="Done"
  onsubmit={() => {
    phraseOpen = false;
    shownPhrase = '';
  }}
>
  <div class="space-y-3">
    <p class="rounded-lg border border-line bg-surface px-3 py-3 font-mono text-sm leading-relaxed break-all select-all" data-testid="sync-phrase">{shownPhrase}</p>
    <button type="button" class="btn" onclick={copyPhrase}>Copy</button>
  </div>
</Modal>

<ConfirmDialog
  bind:open={offOpen}
  title="Turn off sync on this Mac?"
  description="Your data here stays, and your other Macs keep syncing. To turn it back on, you'll need a new code from the server and the pairing phrase."
  confirmLabel="Turn off"
  onconfirm={turnOff}
/>
