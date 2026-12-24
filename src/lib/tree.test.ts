import { describe, expect, it } from 'vitest';
import { buildTree, meetingNodes, pathTo, routeKey, treeKeyAction, visibleNodes } from './tree';
import type { NavCustomer, NavMeeting } from './types';

const nav: NavCustomer[] = [
  {
    id: 'c1',
    name: 'Acme Logistics',
    short_code: 'ACME',
    contact_count: 3,
    series: [
      {
        id: 's1',
        name: 'Quarterly Business Review',
        cadence: 'Quarterly',
        color: null,
        one_off: false,
        meetings: [
          { id: 'm2', title: 'QBR', scheduled_at: '2026-10-15T15:00:00.000Z', status: 'Planned', elsewhere: false },
          { id: 'm1', title: 'QBR', scheduled_at: '2026-07-14T15:00:00.000Z', status: 'Completed', elsewhere: false },
        ],
      },
    ],
  },
  { id: 'c2', name: 'Globex Health', short_code: 'GLX', contact_count: 0, series: [] },
];

const tree = buildTree(nav);
const keys = (expanded: string[]) =>
  visibleNodes(tree, new Set(expanded)).map((r) => `${r.depth}:${r.node.key}`);

describe('buildTree', () => {
  it('nests customers, contacts, series, dashboard and meetings', () => {
    const acme = tree[0]!;
    expect(acme.meta).toBe('ACME');
    expect(acme.children.map((c) => c.key)).toEqual(['contacts:c1', 'series:s1']);
    expect(acme.children[0]!.meta).toBe('3');
    const series = acme.children[1]!;
    expect(series.children.map((c) => c.label)).toEqual(['Dashboard', 'Meetings']);
    const meetings = series.children[1]!;
    expect(meetings.meta).toBe('2');
    expect(meetings.children.map((m) => m.key)).toEqual(['meeting:m2', 'meeting:m1']);
    expect(meetings.children[0]!.label).toMatch(/^2026-10-1[45]$/);
  });

  it('uses stable keys derived from routes', () => {
    expect(routeKey({ kind: 'meetings', seriesId: 's1' })).toBe('meetings:s1');
    expect(routeKey({ kind: 'home' })).toBe('home');
  });
});

describe('visibleNodes', () => {
  it('shows only expanded branches', () => {
    expect(keys([])).toEqual(['0:customer:c1', '0:customer:c2']);
    expect(keys(['customer:c1', 'series:s1'])).toEqual([
      '0:customer:c1',
      '1:contacts:c1',
      '1:series:s1',
      '2:dashboard:s1',
      '2:meetings:s1',
      '0:customer:c2',
    ]);
    // A collapsed parent hides an expanded child.
    expect(keys(['series:s1'])).toEqual(['0:customer:c1', '0:customer:c2']);
  });
});

describe('pathTo', () => {
  it('returns the ancestor chain', () => {
    expect(pathTo(tree, 'meeting:m1').map((n) => n.key)).toEqual([
      'customer:c1',
      'series:s1',
      'meetings:s1',
      'meeting:m1',
    ]);
    expect(pathTo(tree, 'nope')).toEqual([]);
  });
});

describe('treeKeyAction', () => {
  const expanded = new Set(['customer:c1']);
  const rows = visibleNodes(tree, expanded);
  const act = (focused: string, key: string) => treeKeyAction(rows, focused, key, expanded);

  it('moves with arrows, Home and End', () => {
    expect(act('customer:c1', 'ArrowDown')).toEqual({ type: 'focus', key: 'contacts:c1' });
    expect(act('contacts:c1', 'ArrowUp')).toEqual({ type: 'focus', key: 'customer:c1' });
    expect(act('customer:c1', 'ArrowUp')).toBeNull();
    expect(act('series:s1', 'Home')).toEqual({ type: 'focus', key: 'customer:c1' });
    expect(act('customer:c1', 'End')).toEqual({ type: 'focus', key: 'customer:c2' });
  });

  it('expands, enters, collapses and climbs', () => {
    expect(act('series:s1', 'ArrowRight')).toEqual({ type: 'expand', key: 'series:s1' });
    expect(act('customer:c1', 'ArrowRight')).toEqual({ type: 'focus', key: 'contacts:c1' });
    expect(act('customer:c1', 'ArrowLeft')).toEqual({ type: 'collapse', key: 'customer:c1' });
    expect(act('contacts:c1', 'ArrowLeft')).toEqual({ type: 'focus', key: 'customer:c1' });
    expect(act('contacts:c1', 'ArrowRight')).toBeNull();
  });

  it('activates with Enter or Space', () => {
    expect(act('series:s1', 'Enter')).toEqual({ type: 'activate', key: 'series:s1' });
    expect(act('series:s1', ' ')).toEqual({ type: 'activate', key: 'series:s1' });
  });

  it('recovers when the focused row disappeared', () => {
    expect(act('meeting:gone', 'ArrowDown')).toEqual({ type: 'focus', key: 'customer:c1' });
  });
});

describe('meetingNodes', () => {
  const today = new Date('2026-10-29T12:00:00');
  const m = (id: string, date: string): NavMeeting => ({ id, title: 'Sync', scheduled_at: `${date}T15:00:00.000Z`, status: 'Planned', elsewhere: false });
  // Newest first, as the backend sends them.
  const many = [
    m('next', '2026-11-12'),
    m('a', '2026-10-15'),
    m('b', '2026-10-01'),
    m('c', '2026-09-17'),
    m('d', '2026-09-03'),
    m('e', '2026-08-20'),
    m('f', '2026-03-05'),
    m('g', '2025-12-11'),
    m('h', '2025-11-27'),
  ];

  it('keeps upcoming and the last three, folding older ones by year', () => {
    const nodes = meetingNodes('s1', many, 'red', today);
    expect(nodes.map((n) => n.label)).toEqual(['2026-11-12', '2026-10-15', '2026-10-01', '2026-09-17', 'Earlier in 2026', '2025']);
    const [y2026, y2025] = nodes.slice(4);
    expect(y2026!.group).toBe(true);
    expect(y2026!.key).toBe('group:s1:2026');
    expect(y2026!.meta).toBe('3');
    expect(y2026!.children.map((c) => c.key)).toEqual(['meeting:d', 'meeting:e', 'meeting:f']);
    expect(y2025!.children.map((c) => c.key)).toEqual(['meeting:g', 'meeting:h']);
    expect(nodes.every((n) => n.color === 'red')).toBe(true);
  });

  it('does not fold a short list', () => {
    const nodes = meetingNodes('s1', many.slice(0, 6), 'red', today);
    expect(nodes.map((n) => n.group ?? false)).not.toContain(true);
    expect(nodes).toHaveLength(6);
  });

  it('a meeting inside a folded group can still be found and revealed', () => {
    const t = buildTree([{ ...nav[0]!, series: [{ ...nav[0]!.series[0]!, meetings: many }] }], today);
    expect(pathTo(t, 'meeting:h').map((n) => n.key)).toEqual(['customer:c1', 'series:s1', 'meetings:s1', 'group:s1:2025', 'meeting:h']);
  });

  it('series default to red, meetings a softer shade of it', () => {
    const series = buildTree(nav, today)[0]!.children[1]!;
    expect(series.color).toBe('var(--sc-red)');
    expect(series.children[1]!.children[0]!.color).toContain('var(--sc-red)');
    const blue = buildTree([{ ...nav[0]!, series: [{ ...nav[0]!.series[0]!, color: 'blue' }] }], today)[0]!.children[1]!;
    expect(blue.color).toBe('var(--sc-blue)');
  });
});

describe('one-off meetings', () => {
  const withOneOffs: NavCustomer[] = [
    {
      ...nav[0]!,
      series: [
        ...nav[0]!.series,
        { id: 'o1', name: 'Kickoff', cadence: 'OneOff', color: null, one_off: true, meetings: [{ id: 'k1', title: 'Kickoff', scheduled_at: '2026-09-01T15:00:00.000Z', status: 'Completed', elsewhere: false }] },
        { id: 'o2', name: 'Workshop', cadence: 'OneOff', color: null, one_off: true, meetings: [{ id: 'k2', title: 'Workshop', scheduled_at: '2026-11-01T15:00:00.000Z', status: 'Planned', elsewhere: false }] },
      ],
    },
  ];

  it('sit in one folder under the customer, newest first, without their series', () => {
    const acme = buildTree(withOneOffs)[0]!;
    expect(acme.children.map((n) => n.label)).toEqual(['Contacts', 'Quarterly Business Review', 'One-off meetings']);
    const folder = acme.children[2]!;
    expect([folder.key, folder.group, folder.meta]).toEqual(['oneoffs:c1', true, '2']);
    expect(folder.children.map((n) => n.key)).toEqual(['meeting:k2', 'meeting:k1']);
    expect(folder.children.map((n) => [n.label, n.meta])).toEqual([
      ['Workshop', '2026-11-01'],
      ['Kickoff', '2026-09-01'],
    ]);
    expect(pathTo(buildTree(withOneOffs), 'meeting:k1').map((n) => n.key)).toEqual(['customer:c1', 'oneoffs:c1', 'meeting:k1']);
  });

  it('leave no folder when a customer has none', () => {
    expect(tree[0]!.children.map((n) => n.label)).not.toContain('One-off meetings');
  });
});
