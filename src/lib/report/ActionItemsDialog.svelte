<script lang="ts">
  import { untrack } from 'svelte';
  import Badge from '../components/Badge.svelte';
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { formatDateTime } from '../format';
  import { toast } from '../state.svelte';
  import { errorMessage, type ActionItemSent, type ActionPerson, type ActionScope, type SendMethod, type Settings } from '../types';

  interface Props {
    open: boolean;
    meetingId: string;
    settings: Settings;
  }
  let { open = $bindable(), meetingId, settings }: Props = $props();

  // Each owner gets their own email: only their tasks, nobody else's.
  let scope = $state<ActionScope>('ThisMeeting');
  let people = $state<ActionPerson[]>([]);
  let history = $state<ActionItemSent[]>([]);
  let selected = $state<Record<string, boolean>>({});
  let previewing = $state<string | null>(null);
  let note = $state('');
  let method = $state<SendMethod>('MailClient');
  let loading = $state(false);
  let busy = $state(false);
  let error = $state('');

  const smtpReady = $derived(!!settings.smtp.host && !!settings.sender_email);
  const count = $derived(people.filter((p) => selected[p.contact_id]).length);
  const name = (id: string) => people.find((p) => p.contact_id === id)?.name ?? 'Unknown';
  const labels: Record<SendMethod, string> = {
    MailClient: 'Open a draft per person in Outlook',
    SMTP: 'Send now (SMTP)',
    Manual: 'Already sent another way: just record it',
  };

  async function load() {
    loading = true;
    error = '';
    try {
      [people, history] = await Promise.all([api.actionItems(meetingId, scope), api.actionItemsHistory(meetingId)]);
      selected = Object.fromEntries(people.map((p) => [p.contact_id, !!p.email]));
      previewing = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  // Reset each time it opens; untracked, or choosing a scope would re-run it.
  $effect(() => {
    if (!open) return;
    untrack(() => {
      scope = 'ThisMeeting';
      note = '';
      method = smtpReady ? 'SMTP' : 'MailClient';
      void load();
    });
  });

  function setScope(s: ActionScope) {
    scope = s;
    void load();
  }

  async function send() {
    const ids = people.filter((p) => selected[p.contact_id]).map((p) => p.contact_id);
    if (!ids.length) return void (error = 'Pick at least one person');
    if (method !== 'Manual' && !settings.sender_email) {
      return void (error = 'Add your name and email in Settings first: they are the From address.');
    }
    busy = true;
    error = '';
    try {
      const r = await api.sendActionItems(meetingId, { scope, contact_ids: ids, note, method });
      if (r.failed.length) {
        error = r.failed.map(([who, why]) => `${who}: ${why}`).join('\n');
        toast.error(`${r.failed.length} couldn't be sent`);
        await load();
        return;
      }
      open = false;
      toast.success(
        method === 'MailClient' ? `${r.sent} drafts opened in your mail app` : method === 'SMTP' ? `Sent to ${r.sent}` : `Recorded ${r.sent} as sent`,
      );
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title="Send action items"
  description="Each person gets their own email with only their tasks."
  submitLabel={method === 'SMTP' ? `Send to ${count}` : method === 'MailClient' ? `Draft for ${count}` : `Record ${count}`}
  wide
  {busy}
  {error}
  onsubmit={send}
>
  <div class="grid gap-6 md:grid-cols-[1fr_17rem]">
    <div class="space-y-4">
      <fieldset>
        <legend class="label">Which tasks</legend>
        <div class="grid grid-cols-2 gap-2">
          {#each [{ v: 'ThisMeeting', l: 'From this meeting', d: 'Created or updated in this meeting' }, { v: 'AllOpen', l: 'All open', d: 'Everything not closed in this series' }] as o (o.v)}
            <label class="flex cursor-pointer items-start gap-2.5 rounded-xl border p-2.5 text-sm {scope === o.v ? 'border-accent bg-accent-soft/40' : 'border-line'}">
              <input type="radio" class="mt-0.5 accent-(--accent)" name="ai-scope" checked={scope === o.v} onchange={() => setScope(o.v as ActionScope)} />
              <span><span class="font-medium">{o.l}</span><span class="block text-xs text-muted">{o.d}</span></span>
            </label>
          {/each}
        </div>
      </fieldset>

      <fieldset>
        <legend class="label">People <span class="font-normal text-subtle">(closed tasks are left out)</span></legend>
        <div class="max-h-72 space-y-1 overflow-y-auto rounded-xl border border-line p-2" aria-busy={loading}>
          {#if loading}
            <p class="p-2 text-sm text-muted">Loading…</p>
          {:else if !people.length}
            <p class="p-2 text-sm text-muted">{scope === 'ThisMeeting' ? 'No open tasks were created or updated in this meeting.' : 'No open tasks in this series.'}</p>
          {/if}
          {#each people as p (p.contact_id)}
            {@const overdue = p.items.filter((i) => i.overdue).length}
            <div class="rounded-lg {p.email ? '' : 'opacity-60'}">
              <div class="flex items-center gap-2.5 px-1 py-1 text-sm">
                <input type="checkbox" class="size-4 accent-(--accent)" bind:checked={selected[p.contact_id]} disabled={!p.email} aria-label="Send to {p.name}" />
                <span class="min-w-0 flex-1 truncate">
                  <span class="font-medium">{p.name}</span>
                  <Badge team={p.team} />
                </span>
                <span class="text-xs text-muted tabular-nums">
                  {p.items.length} {p.items.length === 1 ? 'item' : 'items'}{#if overdue}<span class="text-danger"> · {overdue} overdue</span>{/if}
                </span>
                <button type="button" class="btn btn-ghost py-0.5 text-xs" aria-expanded={previewing === p.contact_id} onclick={() => (previewing = previewing === p.contact_id ? null : p.contact_id)}>
                  {previewing === p.contact_id ? 'Hide' : 'Preview'}
                </button>
              </div>
              <div class="flex gap-2 px-8 text-xs text-subtle">
                <span>{p.email || 'no email: add one to their contact'}</span>
                {#if p.last_sent}<span>· last sent {formatDateTime(p.last_sent)}</span>{/if}
              </div>
              {#if previewing === p.contact_id}
                <div class="mx-1 mt-1.5 mb-2 rounded-lg bg-surface-2 p-3">
                  <p class="mb-1.5 text-xs text-muted">Subject: <span class="text-fg">{p.subject}</span></p>
                  <pre class="text-xs whitespace-pre-wrap" aria-label="Email to {p.name}">{p.body}</pre>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </fieldset>

      <div>
        <label class="label" for="ai-note">Note <span class="font-normal text-subtle">(optional, added to every email under the greeting)</span></label>
        <textarea id="ai-note" class="input min-h-16" bind:value={note} placeholder="Thanks for a productive session."></textarea>
      </div>

      <fieldset class="space-y-1.5">
        <legend class="label">How</legend>
        {#each (['SMTP', 'MailClient', 'Manual'] as SendMethod[]).filter((m) => m !== 'SMTP' || smtpReady) as m (m)}
          <label class="flex items-center gap-2 text-sm">
            <input type="radio" class="accent-(--accent)" name="ai-method" value={m} bind:group={method} />
            {labels[m]}
          </label>
        {/each}
      </fieldset>
    </div>

    <aside>
      <h3 class="label">Sent from this meeting</h3>
      {#if !history.length}
        <p class="text-xs text-muted">Nothing yet.</p>
      {:else}
        <ul class="max-h-96 space-y-1.5 overflow-y-auto text-xs">
          {#each history as h (h.id)}
            <li class="rounded-lg border border-line p-2">
              <span class="font-medium">{name(h.contact_id) === 'Unknown' ? h.email : name(h.contact_id)}</span>
              <span class="block text-subtle">
                {formatDateTime(h.sent_at)} · {h.item_count} {h.item_count === 1 ? 'item' : 'items'} · {h.scope === 'AllOpen' ? 'all open' : 'this meeting'}
              </span>
              <span class="{h.status === 'Failed' ? 'text-danger' : 'text-muted'}">{h.status === 'Drafted' ? '✎ Drafted' : h.status === 'Failed' ? `✕ Failed: ${h.error ?? ''}` : h.method === 'Manual' ? '✓ Recorded' : '✓ Sent'}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </aside>
  </div>
</Modal>
