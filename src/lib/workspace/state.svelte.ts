import { SvelteSet } from 'svelte/reactivity';
import { api } from '../api';
import { applyFilters, buildFeed, defaultFilters, moveSelection, parseFilters, type FeedItem, type Filters } from '../feed';
import { nav, toast } from '../state.svelte';
import { errorMessage, type Contact, type JoinMode, type DecisionView, type Note, type RecordingStatus, type TaskView, type Workspace } from '../types';

export type EntryMode = 'task' | 'note' | 'decision' | 'update';
export type EditTarget = { kind: 'task' | 'note' | 'decision'; id: string };

const filtersKey = (seriesId: string) => `cadenze.filters.${seriesId}`;

/** All state and actions of one open meeting. Every edit is saved at once. */
const MULTI_TASK_KEY = 'cadenze.multiTaskEntry';
const MULTI_CARD_KEY = 'cadenze.multiCard';

function loadFlag(key: string): boolean {
  try {
    return localStorage.getItem(key) === '1';
  } catch {
    return false;
  }
}

function saveFlag(key: string, on: boolean) {
  try {
    localStorage.setItem(key, on ? '1' : '0');
  } catch {
    // Private window or blocked storage: it just isn't remembered.
  }
}

const loadMultiTask = () => loadFlag(MULTI_TASK_KEY);

export class WorkspaceState {
  ws = $state<Workspace | null>(null);
  filters = $state<Filters>(defaultFilters());
  selectedKey = $state<string | null>(null);
  /** The item whose inline editor is open under it in the feed. */
  editing = $state<EditTarget | null>(null);
  entryMode = $state<EntryMode>('task');
  /** Enter adds the task and stays for the next one, instead of opening it. */
  multiTask = $state(loadMultiTask());
  /** Several cards open at once; off (the default) keeps one, to save screen space. */
  multiCard = $state(loadFlag(MULTI_CARD_KEY));
  /** Bumped to ask the entry bar to take focus. */
  entryFocus = $state(0);
  rollCallOpen = $state(false);
  recording = $state<RecordingStatus | null>(null);
  /** The "tell everyone you're recording" reminder (first recording in a series). */
  noticeOpen = $state(false);
  /** The merge dialog: into a task (null: pick one), with items preselected (`task:<id>` / `note:<id>`). */
  merging = $state<{ into: string | null; items: string[] } | null>(null);
  /** Feed items shown in full (description, updates, links) instead of one line. */
  expanded = new SvelteSet<string>();

  items = $derived(this.ws ? buildFeed(this.ws) : []);
  visible = $derived(
    applyFilters(this.items, this.filters, (contactId) =>
      (this.ws?.teams ?? []).filter((t) => t.members.includes(contactId)).map((t) => t.id),
    ),
  );
  teamName = (id: string) => this.ws?.teams.find((t) => t.id === id)?.name ?? 'Team';
  contactsById = $derived<Record<string, Contact>>(Object.fromEntries((this.ws?.contacts ?? []).map((c) => [c.id, c])));
  // Shared contacts (you, your account manager) first: pickers show them up front.
  liveContacts = $derived(
    (this.ws?.contacts ?? [])
      .filter((c) => !c.deleted_at)
      .sort((a, b) => Number(a.customer_id !== null) - Number(b.customer_id !== null)),
  );
  selected = $derived(this.items.find((i) => i.key === this.selectedKey) ?? null);
  running = $derived(this.ws?.meeting.status === 'InProgress');
  /** Running on another of the user's Macs (seen through sync). */
  elsewhere = $derived(this.running && !!this.ws?.running_elsewhere);
  isRecording = $derived.by(() => this.recording?.meeting_id === this.meetingId);
  allExpanded = $derived(this.visible.length > 0 && this.visible.every((i) => this.expanded.has(i.key)));

  constructor(readonly meetingId: string) {}

  async load() {
    try {
      const ws = await api.getWorkspace(this.meetingId);
      if (!this.ws) {
        try {
          this.filters = parseFilters(localStorage.getItem(filtersKey(ws.series.id)));
        } catch {
          // Storage unavailable: default filters.
        }
      }
      this.ws = ws;
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  /** Runs an action, reporting failures as a toast. Returns undefined on error. */
  private async run<T>(fn: () => Promise<T>): Promise<T | undefined> {
    try {
      return await fn();
    } catch (e) {
      toast.error(errorMessage(e));
      return undefined;
    }
  }

  contactName(id: string): string {
    const c: Contact | undefined = this.contactsById[id];
    if (!c) return 'Unknown';
    return c.deleted_at ? `${c.full_name} (removed)` : c.full_name;
  }

  setFilters(f: Filters) {
    this.filters = f;
    if (!this.ws) return;
    try {
      localStorage.setItem(filtersKey(this.ws.series.id), JSON.stringify(f));
    } catch {
      // Not persisted this time; harmless.
    }
  }

  // Lifecycle

  async start() {
    const m = await this.run(() => api.startMeeting(this.meetingId));
    if (!m || !this.ws) return;
    this.ws.meeting = m;
    this.rollCallOpen = true;
    await nav.refresh();
  }

  async stop() {
    const m = await this.run(() => api.stopMeeting(this.meetingId));
    if (!m || !this.ws) return;
    this.ws.meeting = m;
    // Stopping the meeting also ended and saved any recording.
    await this.refreshRecording();
    this.rollCallOpen = false;
    toast.success('Meeting stopped');
    await nav.refresh();
  }

  // Recording

  async refreshRecording() {
    try {
      this.recording = await api.recordingStatus();
    } catch {
      // Polling; a missed tick is harmless.
    }
  }

  async toggleRecording() {
    if (this.isRecording) {
      this.recording = (await this.run(() => api.stopRecording())) ?? this.recording;
      return;
    }
    try {
      this.began(await api.startRecording(this.meetingId, false));
    } catch (e) {
      if (errorMessage(e) === 'RECORDING_NOTICE_REQUIRED') this.noticeOpen = true;
      else toast.error(errorMessage(e));
    }
  }

  private began(r: RecordingStatus) {
    this.recording = r;
    // The mic records regardless; say why the call side is missing.
    if (r.system_error) toast.error(r.system_error);
  }

  /** The reminder was read and everyone told: record, and don't ask again in this series. */
  async confirmNoticeAndRecord() {
    const r = await this.run(() => api.startRecording(this.meetingId, true));
    if (r) this.began(r);
    if (this.ws) this.ws.series = await api.getSeries(this.ws.series.id);
  }

  // Roll call

  async setPresent(contactId: string, present: boolean) {
    const rc = await this.run(() => api.setAttendance(this.meetingId, contactId, present));
    if (rc && this.ws) this.ws.roll_call = rc;
  }

  async setJoinMode(contactId: string, mode: JoinMode) {
    const rc = await this.run(() => api.setJoinMode(this.meetingId, contactId, mode));
    if (rc && this.ws) this.ws.roll_call = rc;
  }

  async addAttendee(contactId: string) {
    const rc = await this.run(() => api.addAttendee(this.meetingId, contactId));
    if (rc && this.ws) this.ws.roll_call = rc;
  }

  // Selection and entry

  move(delta: number) {
    this.selectedKey = moveSelection(this.visible, this.selectedKey, delta);
  }

  setExpanded(key: string, open: boolean) {
    if (open) {
      // One card at a time: opening this one folds the others and the editor.
      if (!this.multiCard) {
        this.expanded.clear();
        if (this.editing && `${this.editing.kind}:${this.editing.id}` !== key) this.editing = null;
      }
      this.expanded.add(key);
    } else this.expanded.delete(key);
  }

  toggleExpanded(key = this.selectedKey) {
    if (key) this.setExpanded(key, !this.expanded.has(key));
  }

  /** Esc in the list: folds the selected card, else any open ones. True if it folded something. */
  collapseOnEsc(): boolean {
    if (this.selectedKey && this.expanded.has(this.selectedKey)) {
      this.expanded.delete(this.selectedKey);
      return true;
    }
    if (this.expanded.size === 0) return false;
    this.expanded.clear();
    return true;
  }

  /** Expands every visible item, or collapses them all if they already are. */
  toggleAllExpanded() {
    const open = !this.allExpanded;
    // Explicitly asked for, so it opens everything even with one card at a time.
    for (const item of this.visible) {
      if (open) this.expanded.add(item.key);
      else this.expanded.delete(item.key);
    }
  }

  focusEntry(mode: EntryMode) {
    if (mode === 'update' && this.selected?.kind !== 'task') {
      toast.error('Select a task first (J / K), then press U');
      return;
    }
    this.entryMode = mode;
    this.entryFocus++;
  }

  openSelected() {
    const s = this.selected;
    if (!s) return;
    const id = s.kind === 'task' ? s.task.id : s.kind === 'note' ? s.note.id : s.decision.id;
    this.edit(s.kind, id);
  }

  // Tasks

  task(id: string): TaskView | undefined {
    return this.ws?.tasks.find((t) => t.id === id);
  }

  patchTask(view: TaskView) {
    if (!this.ws) return;
    const i = this.ws.tasks.findIndex((t) => t.id === view.id);
    if (i >= 0) this.ws.tasks[i] = view;
    else this.ws.tasks.push(view);
  }

  toggleMultiTask() {
    this.multiTask = !this.multiTask;
    saveFlag(MULTI_TASK_KEY, this.multiTask);
  }

  toggleMultiCard() {
    this.multiCard = !this.multiCard;
    saveFlag(MULTI_CARD_KEY, this.multiCard);
    // Back to one card: keep only the selected one open.
    if (!this.multiCard) {
      for (const k of [...this.expanded]) if (k !== this.selectedKey) this.expanded.delete(k);
    }
  }

  /** Follows a task key link: here if the task is in this meeting, else in its series' meeting. */
  async openTaskKey(key: string) {
    const here = this.ws?.tasks.find((t) => t.task_key.toLowerCase() === key.toLowerCase());
    if (here) return this.showTask(here.id);
    try {
      const link = await api.findTaskByKey(key);
      if (!link.meeting_id) return toast.error(`${link.task_key}'s series has no meetings yet`);
      if (link.meeting_id === this.meetingId) {
        return toast.error(`${link.task_key} is closed, so it isn't in this meeting's list`);
      }
      nav.pendingTask = link.task_id;
      nav.go({ kind: 'meeting', meetingId: link.meeting_id });
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  /** Selects a task and opens its card (folding others with one card at a time). */
  showTask(id: string) {
    const key = `task:${id}`;
    this.editing = null;
    this.selectedKey = key;
    this.setExpanded(key, true);
  }

  /** Opens an item's editor; with one card at a time, everything else folds. */
  edit(kind: EditTarget['kind'], id: string) {
    if (!this.multiCard) this.expanded.clear();
    this.selectedKey = `${kind}:${id}`;
    this.editing = { kind, id };
  }

  /** Leaves the editor (it has saved) with its item selected in the list. */
  closeEditor() {
    if (this.editing) this.selectedKey = `${this.editing.kind}:${this.editing.id}`;
    this.editing = null;
  }

  async createTask(title: string, open: boolean) {
    const view = await this.run(() => api.createTask(this.meetingId, { title }));
    if (!view) return false;
    this.patchTask(view);
    this.selectedKey = `task:${view.id}`;
    if (open) this.edit('task', view.id);
    return true;
  }

  async addUpdate(taskId: string, body: string, percent: number | null) {
    const view = await this.run(() => api.addTaskUpdate(taskId, this.meetingId, body, percent));
    if (!view) return false;
    this.patchTask(view);
    return true;
  }

  async deleteTask(id: string) {
    if ((await this.run(() => api.deleteTask(id))) === undefined) return;
    if (this.ws) {
      this.ws.tasks = this.ws.tasks.filter((t) => t.id !== id);
      this.ws.decisions = this.ws.decisions.map((d) => ({ ...d, task_ids: d.task_ids.filter((t) => t !== id) }));
    }
    this.closeEditorFor(`task:${id}`);
  }

  /** Merges items (`task:<id>` / `note:<id>`) into a task and reloads the feed. */
  async merge(intoId: string, items: string[]) {
    const tasks = items.filter((i) => i.startsWith('task:')).map((i) => i.slice(5));
    const notes = items.filter((i) => i.startsWith('note:')).map((i) => i.slice(5));
    const view = await api.mergeIntoTask(this.meetingId, intoId, { tasks, notes });
    this.editing = null;
    await this.load();
    this.selectedKey = `task:${view.id}`;
    return view;
  }

  // Notes

  patchNote(note: Note) {
    if (!this.ws) return;
    const i = this.ws.notes.findIndex((n) => n.id === note.id);
    if (i >= 0) this.ws.notes[i] = note;
    else this.ws.notes.push(note);
  }

  async createNote(body: string, open: boolean) {
    const note = await this.run(() => api.createNote(this.meetingId, body));
    if (!note) return false;
    this.patchNote(note);
    this.selectedKey = `note:${note.id}`;
    if (open) this.edit('note', note.id);
    return true;
  }

  async deleteNote(id: string) {
    if ((await this.run(() => api.deleteNote(id))) === undefined) return;
    if (this.ws) this.ws.notes = this.ws.notes.filter((n) => n.id !== id);
    this.closeEditorFor(`note:${id}`);
  }

  // Decisions

  patchDecision(d: DecisionView) {
    if (!this.ws) return;
    const i = this.ws.decisions.findIndex((x) => x.id === d.id);
    if (i >= 0) this.ws.decisions[i] = d;
    else this.ws.decisions.push(d);
  }

  /** `taskIds` pre-tags the decision, e.g. with the task selected when D was pressed. */
  async createDecision(title: string, open: boolean, taskIds: string[] = []) {
    const d = await this.run(() =>
      api.createDecision(this.meetingId, { title, body: '', decided_by: [], task_ids: taskIds }),
    );
    if (!d) return false;
    this.patchDecision(d);
    this.selectedKey = `decision:${d.id}`;
    if (open) this.edit('decision', d.id);
    return true;
  }

  /** Links the task to exactly these decisions of this meeting. */
  async setTaskDecisions(taskId: string, decisionIds: string[]) {
    const list = await api.setTaskDecisions(taskId, this.meetingId, decisionIds);
    if (this.ws) this.ws.decisions = list;
  }

  async deleteDecision(id: string) {
    if ((await this.run(() => api.deleteDecision(id))) === undefined) return;
    if (this.ws) this.ws.decisions = this.ws.decisions.filter((d) => d.id !== id);
    this.closeEditorFor(`decision:${id}`);
  }

  private closeEditorFor(key: string) {
    if (this.editing && `${this.editing.kind}:${this.editing.id}` === key) this.editing = null;
    if (this.selectedKey === key) this.selectedKey = null;
  }
}

export function itemLabel(item: FeedItem): string {
  switch (item.kind) {
    case 'task':
      return `${item.task.task_key} ${item.task.title}`;
    case 'note':
      return item.note.body.split('\n')[0] ?? '';
    case 'decision':
      return item.decision.title;
  }
}
