<script lang="ts">
  import { sideLabel } from '../company.svelte';
  import Modal from '../components/Modal.svelte';
  import MultiPicker from '../components/MultiPicker.svelte';
  import { api } from '../api';
  import { errorMessage, type Contact, type TeamView } from '../types';

  interface Props {
    open: boolean;
    seriesId: string;
    /** The customer's contacts plus shared ones. */
    contacts: Contact[];
    /** Editing an existing team; null creates one. */
    team: TeamView | null;
    onsaved: (t: TeamView) => void;
  }
  let { open = $bindable(), seriesId, contacts, team, onsaved }: Props = $props();

  let name = $state('');
  let members = $state<string[]>([]);
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (open) {
      name = team?.name ?? '';
      members = team ? [...team.members] : [];
      error = '';
    }
  });

  // Anyone, from any side.
  const choosable = $derived(
    contacts
      .filter((c) => !c.deleted_at)
      .map((c) => ({
        id: c.id,
        label: c.full_name,
        sublabel: `${c.customer_id === null ? 'Shared · ' : ''}${sideLabel(c.team)}${c.title ? ` · ${c.title}` : ''}`,
      })),
  );
  const nameOf = (id: string) => contacts.find((c) => c.id === id)?.full_name ?? 'Removed contact';

  async function submit() {
    busy = true;
    error = '';
    try {
      let t = team ? await api.renameTeam(team.id, name) : await api.createTeam(seriesId, name);
      t = await api.setTeamMembers(t.id, members);
      open = false;
      onsaved(t);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  bind:open
  title={team ? `Edit ${team.name}` : 'New team'}
  description="A working group for this series. It can own tasks, and everyone in it gets them in their action items. Pick people from any side; they can be in several teams."
  submitLabel={team ? 'Save' : 'Create team'}
  {busy}
  {error}
  onsubmit={submit}
>
  <div class="space-y-4">
    <div>
      <label class="label" for="team-name">Name</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="team-name" class="input" placeholder="Server Team" bind:value={name} autofocus required />
    </div>
    <MultiPicker
      label="Members"
      placeholder="Type a name, Enter to add"
      items={choosable}
      selected={members}
      labelFor={nameOf}
      onchange={(ids) => (members = ids)}
    />
  </div>
</Modal>
