<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { pickFile, pickSaveFile } from '../files';
  import { toast } from '../state.svelte';
  import { errorMessage, TEAMS, type Contact, type CsvKind, type CsvPreview, type EmailMapping, type Team } from '../types';

  interface Props {
    open: boolean;
    seriesId: string;
    /** Null when importing tasks at the series level. */
    meetingId: string | null;
    customerId: string;
    onimported: () => void;
  }
  let { open = $bindable(), seriesId, meetingId, customerId, onimported }: Props = $props();

  let kind = $state<CsvKind>('Tasks');
  let path = $state<string | null>(null);
  let preview = $state<CsvPreview | null>(null);
  let contacts = $state<Contact[]>([]);
  // Per unknown email: '' = undecided, 'new' = create, or an existing contact id.
  let choice = $state<Record<string, string>>({});
  let newName = $state<Record<string, string>>({});
  let newTeam = $state<Record<string, Team>>({});
  let busy = $state(false);
  let error = $state('');

  const target = $derived({ series_id: seriesId, meeting_id: meetingId });
  const rows = $derived(preview ? (preview.kind === 'Tasks' ? preview.tasks.length : preview.notes.length) : 0);
  const undecided = $derived(preview ? preview.unmatched.filter((u) => !choice[u.email]).length : 0);
  const ready = $derived(!!preview && rows > 0 && preview.errors.length === 0 && undecided === 0);

  $effect(() => {
    if (!open) return;
    if (!meetingId) kind = 'Tasks';
    path = null;
    preview = null;
    error = '';
    void api.listContacts(customerId).then((c) => (contacts = c));
  });

  // A guess at a name from an address: "dana.whitfield@" -> "Dana Whitfield".
  const guessName = (email: string) =>
    email
      .split('@')[0]!
      .split(/[._-]+/)
      .filter(Boolean)
      .map((w) => w[0]!.toUpperCase() + w.slice(1))
      .join(' ');

  async function template() {
    try {
      const p = await pickSaveFile(`Cadenze-${kind.toLowerCase()}-template.csv`, 'CSV', ['csv']);
      if (!p) return;
      await api.writeCsvTemplate(kind, p);
      toast.success(`Template saved to ${p}`);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function choose() {
    try {
      const p = await pickFile('CSV', ['csv']);
      if (!p) return;
      path = p;
      await refresh();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function refresh() {
    if (!path) return;
    error = '';
    preview = await api.previewCsv(kind, target, path);
    for (const u of preview.unmatched) {
      choice[u.email] ??= '';
      newName[u.email] ??= guessName(u.email);
      newTeam[u.email] ??= 'Customer';
    }
  }

  async function run() {
    if (!path || !preview) return;
    if (!ready) return void (error = 'Resolve the problems above first');
    const mappings: Record<string, EmailMapping> = {};
    for (const u of preview.unmatched) {
      const c = choice[u.email]!;
      mappings[u.email] =
        c === 'new' ? { kind: 'Create', full_name: newName[u.email]!, team: newTeam[u.email]! } : { kind: 'Existing', contact_id: c };
    }
    busy = true;
    try {
      const out = await api.importCsv(kind, target, path, mappings);
      open = false;
      toast.success(
        `Imported ${out.created} ${kind === 'Tasks' ? 'task' : 'note'}${out.created === 1 ? '' : 's'}` +
          (out.contacts_created ? ` and ${out.contacts_created} new contact${out.contacts_created === 1 ? '' : 's'}` : '') +
          '. A backup was taken first.',
      );
      onimported();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal bind:open title="Import from CSV" description="Nothing is written until you press Import; a backup is taken first." submitLabel={rows ? `Import ${rows}` : 'Import'} wide {busy} {error} onsubmit={run}>
  <div class="flex flex-wrap items-end gap-3">
    <fieldset>
      <legend class="label">What</legend>
      <div class="flex gap-2">
        {#each ['Tasks', 'Notes'] as const as k (k)}
          <label class="flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-sm {kind === k ? 'border-accent bg-accent-soft' : 'border-line'} {k === 'Notes' && !meetingId ? 'opacity-50' : ''}">
            <input type="radio" class="accent-(--accent)" name="csv-kind" value={k} bind:group={kind} disabled={k === 'Notes' && !meetingId} onchange={refresh} />
            {k}
          </label>
        {/each}
      </div>
    </fieldset>
    <button type="button" class="btn" onclick={template}>Download template</button>
    <button type="button" class="btn btn-primary" onclick={choose}>{path ? 'Choose another file' : 'Choose CSV file…'}</button>
  </div>
  {#if !meetingId}<p class="text-xs text-subtle">Notes belong to a meeting; import them from the meeting itself.</p>{/if}

  {#if path}<p class="truncate font-mono text-xs text-muted" title={path}>{path}</p>{/if}

  {#if preview}
    <section aria-label="Preview" class="space-y-3">
      <p class="text-sm">
        <span class="font-semibold">{rows}</span> {kind === 'Tasks' ? 'task' : 'note'}{rows === 1 ? '' : 's'} ready
        {#if preview.errors.length}· <span class="font-semibold text-danger">{preview.errors.length} problem{preview.errors.length === 1 ? '' : 's'}</span>{/if}
      </p>

      {#if preview.errors.length}
        <ul class="max-h-40 space-y-1 overflow-y-auto rounded-xl border border-danger/40 bg-danger-soft/40 p-3 text-sm" aria-label="Problems">
          {#each preview.errors as e, i (i)}
            <li><span class="font-mono text-xs text-muted">Line {e.line}</span> {e.message}</li>
          {/each}
        </ul>
        <p class="text-xs text-muted">Fix these in the file, save it, then choose it again.</p>
      {/if}

      {#if preview.unmatched.length}
        <div>
          <h3 class="label">Assignees not found by email ({undecided} to decide)</h3>
          <ul class="space-y-2">
            {#each preview.unmatched as u (u.email)}
              <li class="grid grid-cols-[1fr_14rem] items-start gap-3 rounded-xl border border-line p-3 text-sm">
                <div>
                  <div class="font-medium">{u.email}</div>
                  <div class="text-xs text-subtle">Line{u.lines.length > 1 ? 's' : ''} {u.lines.join(', ')}</div>
                  {#if choice[u.email] === 'new'}
                    <div class="mt-2 grid grid-cols-[1fr_8rem] gap-2">
                      <input class="input py-1.5" aria-label="Name for {u.email}" bind:value={newName[u.email]} />
                      <select class="input py-1.5" aria-label="Team for {u.email}" bind:value={newTeam[u.email]}>
                        {#each TEAMS as t (t)}<option value={t}>{t}</option>{/each}
                      </select>
                    </div>
                  {/if}
                </div>
                <select class="input py-1.5" aria-label="Contact for {u.email}" bind:value={choice[u.email]}>
                  <option value="">Choose…</option>
                  <option value="new">Create a new contact</option>
                  {#each contacts as c (c.id)}<option value={c.id}>{c.full_name}{c.email ? ` (${c.email})` : ''}</option>{/each}
                </select>
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if Object.keys(preview.matched).length}
        <p class="text-xs text-muted">Matched by email: {Object.entries(preview.matched).map(([e, n]) => `${n} (${e})`).join(', ')}</p>
      {/if}
    </section>
  {/if}
</Modal>
