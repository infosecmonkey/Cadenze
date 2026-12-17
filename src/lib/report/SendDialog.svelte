<script lang="ts">
  import Badge from '../components/Badge.svelte';
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { fuzzyFilter } from '../fuzzy';
  import { formatDateTime } from '../format';
  import { toast } from '../state.svelte';
  import {
    errorMessage,
    fillTemplate,
    TEAMS,
    type Contact,
    type Minutes,
    type ReportView,
    type SendMethod,
    type Settings,
  } from '../types';
  import { isValidEmail } from '../validation';

  interface Props {
    open: boolean;
    report: ReportView | null;
    /** Every version of this meeting's minutes, for the send history. */
    reports: ReportView[];
    minutes: Minutes;
    contacts: Contact[];
    /** The series' default distribution (pre-checked). */
    defaults: string[];
    settings: Settings;
    onsent: (r: ReportView) => void;
    /** Called when the dialog saved the sender into Settings. */
    onsettings: (s: Settings) => void;
  }
  let { open = $bindable(), report, reports, minutes, contacts, defaults, settings, onsent, onsettings }: Props =
    $props();

  let selected = $state<Record<string, boolean>>({});
  let subject = $state('');
  let body = $state('');
  let method = $state<SendMethod>('MailClient');
  let query = $state('');
  let busy = $state(false);
  let error = $state('');
  // Sender, asked for here the first time instead of sending people to Settings.
  let fromName = $state('');
  let fromEmail = $state('');

  const smtpReady = $derived(!!settings.smtp.host && !!settings.sender_email);
  const needsSender = $derived(!settings.sender_email && method !== 'Manual');
  // Likely "me": Internal contacts with an email.
  const selfCandidates = $derived(contacts.filter((c) => !c.deleted_at && c.team === 'Internal' && c.email));
  const live = $derived(contacts.filter((c) => !c.deleted_at));
  const shown = $derived(fuzzyFilter(live, query, (c) => `${c.full_name} ${c.organization} ${c.email}`));
  const name = (id: string) => contacts.find((c) => c.id === id)?.full_name ?? 'Unknown';
  const history = $derived(
    reports.flatMap((r) => r.distributions.map((d) => ({ ...d, version: r.version }))).sort((a, b) => b.sent_at.localeCompare(a.sent_at)),
  );
  const count = $derived(Object.values(selected).filter(Boolean).length);

  $effect(() => {
    if (!open) return;
    selected = Object.fromEntries(live.map((c) => [c.id, defaults.includes(c.id) && !!c.email]));
    const vars = { customer: minutes.customer, series: minutes.series, title: minutes.title, date: minutes.date };
    subject = fillTemplate(settings.subject_template, vars);
    body = fillTemplate(settings.body_template, vars);
    method = smtpReady ? 'SMTP' : 'MailClient';
    query = '';
    error = '';
    fromName = settings.sender_name;
    fromEmail = settings.sender_email;
  });

  const labels: Record<SendMethod, string> = {
    MailClient: 'Open a draft in Outlook',
    SMTP: 'Send now (SMTP)',
    Manual: 'Already sent another way: just record it',
  };

  async function send() {
    if (!report) return;
    const ids = live.filter((c) => selected[c.id]).map((c) => c.id);
    if (!ids.length) return void (error = 'Pick at least one recipient');
    if (needsSender && (!fromName.trim() || !isValidEmail(fromEmail) || !fromEmail.trim())) {
      return void (error = 'Enter your name and email in From. They are saved for next time.');
    }
    busy = true;
    error = '';
    try {
      if (needsSender) {
        const saved = await api.saveSettings({ ...$state.snapshot(settings), sender_name: fromName, sender_email: fromEmail });
        onsettings(saved);
      }
      const updated = await api.sendReport(report.id, { contact_ids: ids, subject, body, method });
      open = false;
      toast.success(
        method === 'MailClient' ? 'Draft opened in your mail app' : method === 'SMTP' ? `Sent to ${ids.length}` : 'Recorded as sent',
      );
      onsent(updated);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title="Send minutes v{report?.version ?? ''}"
  description={report?.file_name}
  submitLabel={method === 'SMTP' ? `Send to ${count}` : method === 'MailClient' ? `Draft for ${count}` : `Record ${count}`}
  wide
  {busy}
  {error}
  onsubmit={send}
>
  <div class="grid gap-6 md:grid-cols-[1fr_17rem]">
    <div class="space-y-4">
      <fieldset>
        <legend class="label">Recipients <span class="font-normal text-subtle">(series default list is pre-checked)</span></legend>
        <input class="input mb-2 py-1.5" placeholder="Filter people" aria-label="Filter recipients" bind:value={query} />
        <div class="max-h-56 space-y-3 overflow-y-auto rounded-xl border border-line p-3">
          {#each TEAMS as team (team)}
            {@const people = shown.filter((c) => c.team === team)}
            {#if people.length}
              <div>
                <Badge {team} />
                {#each people as c (c.id)}
                  <label class="mt-1 flex items-center gap-2.5 rounded-md px-1 py-1 text-sm {c.email ? 'cursor-pointer hover:bg-surface-2' : 'opacity-60'}">
                    <input type="checkbox" class="size-4 accent-(--accent)" bind:checked={selected[c.id]} disabled={!c.email} />
                    <span class="min-w-0 flex-1 truncate">{c.full_name}</span>
                    <span class="truncate text-xs text-subtle">{c.email || 'no email'}</span>
                  </label>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </fieldset>
      {#if needsSender}
        <fieldset class="rounded-xl border border-accent/40 bg-accent-soft/40 p-3">
          <legend class="label px-1">From <span class="font-normal text-subtle">(needed once; saved to Settings)</span></legend>
          {#if selfCandidates.length}
            <div class="mb-2 flex flex-wrap items-center gap-1.5 text-xs">
              <span class="text-muted">That's me:</span>
              {#each selfCandidates as c (c.id)}
                <button
                  type="button"
                  class="btn py-0.5 text-xs"
                  onclick={() => {
                    fromName = c.full_name;
                    fromEmail = c.email;
                  }}
                >
                  {c.full_name}
                </button>
              {/each}
            </div>
          {/if}
          <div class="grid grid-cols-2 gap-2">
            <input class="input py-1.5" aria-label="Your name" placeholder="Your name" bind:value={fromName} autocomplete="name" />
            <input class="input py-1.5" type="email" aria-label="Your email" placeholder="you@company.com" bind:value={fromEmail} autocomplete="email" />
          </div>
        </fieldset>
      {/if}
      <div>
        <label class="label" for="send-subject">Subject</label>
        <input id="send-subject" class="input" bind:value={subject} />
      </div>
      <div>
        <label class="label" for="send-body">Message</label>
        <textarea id="send-body" class="input min-h-28" bind:value={body}></textarea>
      </div>
      <fieldset>
        <legend class="label">How</legend>
        <div class="space-y-1.5">
          {#each ['MailClient', 'SMTP', 'Manual'] as const as m (m)}
            <label class="flex items-center gap-2.5 text-sm {m === 'SMTP' && !smtpReady ? 'opacity-60' : ''}">
              <input type="radio" name="send-method" value={m} bind:group={method} disabled={m === 'SMTP' && !smtpReady} class="accent-(--accent)" />
              {labels[m]}
              {#if m === 'SMTP' && !smtpReady}<span class="text-xs text-subtle">(set up in Settings)</span>{/if}
            </label>
          {/each}
        </div>
      </fieldset>
    </div>

    <section aria-label="Send history">
      <h3 class="label">History for this meeting</h3>
      {#if history.length === 0}
        <p class="text-sm text-subtle">Not sent yet.</p>
      {:else}
        <ol class="max-h-[26rem] space-y-2 overflow-y-auto text-xs">
          {#each history as h (h.id)}
            <li class="rounded-lg border border-line p-2">
              <div class="flex justify-between gap-2">
                <span class="font-medium text-fg">{name(h.contact_id)}</span>
                <span class={h.status === 'Failed' ? 'text-danger' : h.status === 'Sent' ? 'text-success' : 'text-muted'}>
                  {h.status === 'Failed' ? '✕' : h.status === 'Sent' ? '✓' : '✎'} {h.status}
                </span>
              </div>
              <div class="text-subtle">v{h.version} · {h.method === 'MailClient' ? 'Outlook draft' : h.method} · {formatDateTime(h.sent_at)}</div>
              {#if h.error}<div class="mt-0.5 text-danger">{h.error}</div>{/if}
            </li>
          {/each}
        </ol>
      {/if}
    </section>
  </div>
</Modal>
