import type { DecisionView, Note, TaskStatus, TaskView, Workspace } from './types';

export type FeedItem =
  | { kind: 'task'; key: string; task: TaskView; carriedOver: boolean; updatedHere: boolean }
  | { kind: 'note'; key: string; note: Note }
  | { kind: 'decision'; key: string; decision: DecisionView };

export type ItemKind = FeedItem['kind'];

export interface Filters {
  kinds: Record<ItemKind, boolean>;
  /** Effective task statuses to show; empty means all. */
  statuses: TaskStatus[];
  /** 'any', 'none' (unassigned), or a contact id. */
  assignee: string;
}

export const defaultFilters = (): Filters => ({
  kinds: { task: true, note: true, decision: true },
  statuses: [],
  assignee: 'any',
});

/**
 * Carried-over tasks first (by key), then everything from this meeting in the
 * order it was captured.
 */
export function buildFeed(ws: Workspace): FeedItem[] {
  const meetingId = ws.meeting.id;
  const carried: FeedItem[] = [];
  const here: { at: string; item: FeedItem }[] = [];
  for (const task of ws.tasks) {
    const carriedOver = task.created_in_meeting_id !== meetingId;
    const updatedHere = task.updates.some((u) => u.meeting_id === meetingId);
    const item: FeedItem = { kind: 'task', key: `task:${task.id}`, task, carriedOver, updatedHere };
    if (carriedOver) carried.push(item);
    else here.push({ at: task.created_at, item });
  }
  for (const note of ws.notes) here.push({ at: note.created_at, item: { kind: 'note', key: `note:${note.id}`, note } });
  for (const decision of ws.decisions) {
    here.push({ at: decision.created_at, item: { kind: 'decision', key: `decision:${decision.id}`, decision } });
  }
  here.sort((a, b) => a.at.localeCompare(b.at));
  return [...carried, ...here.map((h) => h.item)];
}

/**
 * Status and assignee filters narrow tasks only; notes and decisions follow their chip.
 * The assignee is a contact id (their tasks, including those their teams own) or `team:<id>`.
 */
export function applyFilters(items: FeedItem[], f: Filters, teamsOf: (contactId: string) => string[] = () => []): FeedItem[] {
  return items.filter((item) => {
    if (!f.kinds[item.kind]) return false;
    if (item.kind !== 'task') return true;
    const t = item.task;
    const teams = t.teams ?? [];
    if (f.statuses.length && !f.statuses.includes(t.effective_status)) return false;
    if (f.assignee === 'none') return t.assignees.length === 0 && teams.length === 0;
    if (f.assignee.startsWith('team:')) return teams.includes(f.assignee.slice(5));
    if (f.assignee !== 'any') {
      return t.assignees.some((a) => a.contact_id === f.assignee) || teamsOf(f.assignee).some((id) => teams.includes(id));
    }
    return true;
  });
}

export function isDefaultFilters(f: Filters): boolean {
  const d = defaultFilters();
  return (
    f.kinds.task === d.kinds.task &&
    f.kinds.note === d.kinds.note &&
    f.kinds.decision === d.kinds.decision &&
    f.statuses.length === 0 &&
    f.assignee === 'any'
  );
}

/** Reads stored filters, tolerating anything malformed. */
export function parseFilters(raw: string | null): Filters {
  const d = defaultFilters();
  if (!raw) return d;
  try {
    const v = JSON.parse(raw) as Partial<Filters>;
    return {
      kinds: {
        task: v.kinds?.task !== false,
        note: v.kinds?.note !== false,
        decision: v.kinds?.decision !== false,
      },
      statuses: Array.isArray(v.statuses) ? v.statuses.filter((s) => typeof s === 'string') : [],
      assignee: typeof v.assignee === 'string' ? v.assignee : 'any',
    };
  } catch {
    return d;
  }
}

/** Index after moving `delta` from the selected key, clamped to the list. */
export function moveSelection(items: FeedItem[], selected: string | null, delta: number): string | null {
  if (!items.length) return null;
  const i = items.findIndex((it) => it.key === selected);
  if (i < 0) return items[delta > 0 ? 0 : items.length - 1]!.key;
  return items[Math.max(0, Math.min(items.length - 1, i + delta))]!.key;
}
