import { describe, expect, it } from 'vitest';
import { applyFilters, buildFeed, defaultFilters, isDefaultFilters, moveSelection, parseFilters } from './feed';
import type { DecisionView, Note, TaskView, Workspace } from './types';

const row = (id: string, at: string) => ({ id, created_at: at, updated_at: at, deleted_at: null });

function task(id: string, at: string, opts: Partial<TaskView> = {}): TaskView {
  return {
    ...row(id, at),
    customer_id: 'c',
    series_id: 's',
    created_in_meeting_id: 'm2',
    task_seq: 1,
    task_key: `ACME-${id}`,
    title: id,
    description: '',
    severity: 'Medium',
    criticality: 'Medium',
    status: 'Open',
    due_date: null,
    due_time: null,
    percent_complete: 0,
    closed_at: null,
    effective_status: 'Open',
    assignees: [],
    teams: [],
    merged_count: 0,
    merged_into_key: null,
    merged_into_id: null,
    updates: [],
    steps: [],
    ...opts,
  };
}

const note = (id: string, at: string): Note => ({ ...row(id, at), meeting_id: 'm2', body: id });
const decision = (id: string, at: string): DecisionView => ({
  ...row(id, at),
  meeting_id: 'm2',
  title: id,
  body: '',
  decided_by: [],
  task_ids: [],
});

const assignee = (contact_id: string) => ({ ...row(`a-${contact_id}`, 't'), task_id: 'x', contact_id, is_primary: true });

const ws = {
  meeting: { id: 'm2' },
  tasks: [
    task('old', '2026-10-01T10:00:00.000Z', { created_in_meeting_id: 'm1' }),
    task('new', '2026-10-29T10:05:00.000Z', {
      effective_status: 'Delayed',
      assignees: [assignee('dana')],
      updates: [{ ...row('u', 't'), task_id: 'new', meeting_id: 'm2', body: '', percent_complete: 10, copied_from: null }],
    }),
  ],
  notes: [note('n1', '2026-10-29T10:01:00.000Z')],
  decisions: [decision('d1', '2026-10-29T10:10:00.000Z')],
} as unknown as Workspace;

describe('buildFeed', () => {
  it('puts carried-over tasks first, then this meeting in capture order', () => {
    const feed = buildFeed(ws);
    expect(feed.map((i) => i.key)).toEqual(['task:old', 'note:n1', 'task:new', 'decision:d1']);
    const [old, , fresh] = feed;
    expect(old?.kind === 'task' && old.carriedOver).toBe(true);
    expect(fresh?.kind === 'task' && fresh.updatedHere).toBe(true);
  });
});

describe('team owners', () => {
  const feed = buildFeedFor();
  function buildFeedFor() {
    return [
      { kind: 'task', key: 't:a', task: task('a', '2026-01-01', { teams: ['net'] }) },
      { kind: 'task', key: 't:b', task: task('b', '2026-01-02') },
    ] as unknown as Parameters<typeof applyFilters>[0];
  }
  it('filters by team, by a member of an owning team, and treats team-owned tasks as assigned', () => {
    const keys = (assignee: string, teamsOf = (_: string): string[] => []) =>
      applyFilters(feed, { ...defaultFilters(), assignee }, teamsOf).map((i) => i.key);
    expect(keys('team:net')).toEqual(['t:a']);
    expect(keys('dana', (id) => (id === 'dana' ? ['net'] : []))).toEqual(['t:a']);
    expect(keys('none')).toEqual(['t:b']);
  });
});

describe('applyFilters', () => {
  const feed = buildFeed(ws);
  const keys = (f: Partial<ReturnType<typeof defaultFilters>>) =>
    applyFilters(feed, { ...defaultFilters(), ...f }).map((i) => i.key);

  it('toggles kinds', () => {
    expect(keys({ kinds: { task: false, note: true, decision: true } })).toEqual(['note:n1', 'decision:d1']);
  });

  it('filters tasks by effective status, leaving other kinds', () => {
    expect(keys({ statuses: ['Delayed'] })).toEqual(['note:n1', 'task:new', 'decision:d1']);
  });

  it('filters tasks by assignee', () => {
    expect(keys({ assignee: 'dana' })).toContain('task:new');
    expect(keys({ assignee: 'dana' })).not.toContain('task:old');
    expect(keys({ assignee: 'none' })).toContain('task:old');
    expect(keys({ assignee: 'none' })).not.toContain('task:new');
  });
});

describe('filter persistence', () => {
  it('round-trips and tolerates junk', () => {
    const f = { ...defaultFilters(), statuses: ['Open' as const], assignee: 'dana' };
    expect(parseFilters(JSON.stringify(f))).toEqual(f);
    expect(parseFilters('not json')).toEqual(defaultFilters());
    expect(parseFilters(null)).toEqual(defaultFilters());
    expect(isDefaultFilters(defaultFilters())).toBe(true);
    expect(isDefaultFilters(f)).toBe(false);
  });
});

describe('moveSelection', () => {
  const feed = buildFeed(ws);
  it('moves and clamps', () => {
    expect(moveSelection(feed, null, 1)).toBe('task:old');
    expect(moveSelection(feed, null, -1)).toBe('decision:d1');
    expect(moveSelection(feed, 'task:old', 1)).toBe('note:n1');
    expect(moveSelection(feed, 'task:old', -1)).toBe('task:old');
    expect(moveSelection(feed, 'decision:d1', 1)).toBe('decision:d1');
    expect(moveSelection([], null, 1)).toBeNull();
  });
});
