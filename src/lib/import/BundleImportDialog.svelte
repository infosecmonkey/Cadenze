<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import { api } from '../api';
  import { pickFile } from '../files';
  import { formatDateTime } from '../format';
  import { nav, toast } from '../state.svelte';
  import { errorMessage, type Choice, type ImportPlan } from '../types';

  let { open = $bindable() }: { open: boolean } = $props();

  let path = $state<string | null>(null);
  let plan = $state<ImportPlan | null>(null);
  let merge = $state(false);
  let theirsForAll = $state(false);
  let choices = $state<Record<string, Choice>>({});
  let busy = $state(false);
  let error = $state('');

  const options = $derived({ merge_customer: merge, choices: $state.snapshot(choices), theirs_for_all: theirsForAll });
  const totals = $derived.by(() => {
    const t = { insert: 0, update: 0, unchanged: 0, keep: 0, skip: 0 };
    for (const c of Object.values(plan?.counts ?? {})) {
      t.insert += c.insert;
      t.update += c.update;
      t.unchanged += c.unchanged;
      t.keep += c.keep;
      t.skip += c.skip;
    }
    return t;
  });
  const blocked = $derived(!!plan?.customer_clash && !merge);

  $effect(() => {
    if (!open) return;
    path = null;
    plan = null;
    merge = false;
    theirsForAll = false;
    choices = {};
    error = '';
  });

  async function choose() {
    try {
      const p = await pickFile('Cadenze bundle', ['cadenze', 'fmeet']);
      if (!p) return;
      path = p;
      choices = {};
      await refresh();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function refresh() {
    if (!path) return;
    try {
      error = '';
      plan = await api.previewBundle(path, options);
    } catch (e) {
      plan = null;
      error = errorMessage(e);
    }
  }

  function setChoice(key: string, c: Choice) {
    choices[key] = c;
    void refresh();
  }

  const show = (v: unknown) => (v === null || v === undefined || v === '' ? '—' : typeof v === 'string' ? v : JSON.stringify(v));

  async function run() {
    if (!path || !plan) return;
    if (blocked) return void (error = 'Choose whether to merge into your existing customer first');
    busy = true;
    try {
      const res = await api.importBundle(path, options);
      open = false;
      const t = res.plan.counts;
      const added = Object.values(t).reduce((n, c) => n + c.insert, 0);
      const updated = Object.values(t).reduce((n, c) => n + c.update, 0);
      toast.success(`Imported: ${added} added, ${updated} updated. A backup was taken first.`);
      await nav.refresh();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal bind:open title="Import a Cadenze bundle" description="Review what changes before anything is written. A backup is taken first." submitLabel="Import" wide {busy} {error} onsubmit={run}>
  <div class="flex items-center gap-3">
    <button type="button" class="btn btn-primary" onclick={choose}>{path ? 'Choose another file' : 'Choose a bundle file…'}</button>
    {#if path}<span class="truncate font-mono text-xs text-muted" title={path}>{path}</span>{/if}
  </div>

  {#if plan}
    <section aria-label="Bundle" class="rounded-xl border border-line p-3 text-sm">
      <p>
        <span class="font-semibold">{plan.manifest.scope.kind === 'series' ? `Series ${plan.manifest.scope.name}` : `Customer ${plan.manifest.scope.name}`}</span>
        <span class="text-muted"> · {plan.manifest.scope.customer}</span>
      </p>
      <p class="text-xs text-muted">Exported by {plan.manifest.exported_by} on {formatDateTime(plan.manifest.exported_at)}</p>
      <p class="mt-2">
        <span class="font-semibold">{totals.insert}</span> new ·
        <span class="font-semibold">{totals.update}</span> to update ·
        <span class="font-semibold">{totals.keep}</span> kept as yours ·
        <span class="text-muted">{totals.unchanged} unchanged{totals.skip ? `, ${totals.skip} already here` : ''}</span>
      </p>
    </section>

    {#if plan.customer_clash}
      <label class="flex items-start gap-3 rounded-xl border border-accent/40 bg-accent-soft/40 p-3 text-sm">
        <input type="checkbox" class="mt-0.5 size-4 accent-(--accent)" bind:checked={merge} onchange={refresh} />
        <span>
          <span class="font-medium">Merge into your “{plan.customer_clash.local_name}”</span><br />
          <span class="text-muted">You already have a customer with short code {plan.customer_clash.short_code}. The bundle's “{plan.customer_clash.incoming_name}” will be merged into it; task keys that clash get new numbers.</span>
        </span>
      </label>
    {/if}

    {#if plan.matched_contacts.length}
      <p class="text-xs text-muted">Contacts matched to yours by email: {plan.matched_contacts.join(', ')}</p>
    {/if}
    {#if plan.rekeyed.length}
      <div class="text-sm">
        <h3 class="label">Task keys changed to avoid clashes</h3>
        <ul class="space-y-0.5 text-xs">
          {#each plan.rekeyed as r (r.old_key + r.title)}<li><span class="font-mono">{r.old_key} → {r.new_key}</span> {r.title}</li>{/each}
        </ul>
      </div>
    {/if}
    {#each plan.warnings as w, i (i)}<p class="text-xs text-orange-700 dark:text-orange-300">{w}</p>{/each}

    {#if plan.conflicts.length}
      <section aria-label="Conflicts">
        <div class="mb-2 flex items-center justify-between">
          <h3 class="label">Differences ({plan.conflicts.length}) <span class="font-normal text-subtle">· the newer version is picked unless you choose</span></h3>
          <label class="flex items-center gap-2 text-xs">
            <input type="checkbox" class="accent-(--accent)" bind:checked={theirsForAll} onchange={refresh} /> Take theirs for all
          </label>
        </div>
        <ul class="max-h-80 space-y-2 overflow-y-auto">
          {#each plan.conflicts as c (c.key)}
            <li class="rounded-xl border border-line p-3 text-sm">
              <div class="mb-1.5 flex items-center justify-between gap-3">
                <span class="font-medium">{c.label}</span>
                <div class="flex gap-1" role="radiogroup" aria-label="Version for {c.label}">
                  {#each ['Mine', 'Theirs'] as const as v (v)}
                    <label class="flex items-center gap-1 rounded-md border px-2 py-0.5 text-xs {c.choice === v ? 'border-accent bg-accent-soft' : 'border-line'} {theirsForAll ? 'opacity-60' : ''}">
                      <input type="radio" class="sr-only" name="c-{c.key}" checked={c.choice === v} disabled={theirsForAll} onchange={() => setChoice(c.key, v)} />
                      {v === 'Mine' ? 'Keep mine' : 'Take theirs'}{c.default === v ? ' (newer)' : ''}
                    </label>
                  {/each}
                </div>
              </div>
              <table class="w-full text-xs">
                <thead class="text-left text-subtle"><tr><th class="w-1/5 font-medium">Field</th><th class="w-2/5 font-medium">Mine</th><th class="w-2/5 font-medium">Theirs</th></tr></thead>
                <tbody>
                  {#each c.fields as f (f.field)}
                    <tr class="align-top"><td class="py-0.5 text-muted">{f.field}</td><td class="py-0.5 break-words">{show(f.mine)}</td><td class="py-0.5 break-words">{show(f.theirs)}</td></tr>
                  {/each}
                </tbody>
              </table>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  {/if}
</Modal>
