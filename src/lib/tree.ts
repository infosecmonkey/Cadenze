import { isoDate } from './format';
import { seriesColor, type NavCustomer, type NavMeeting } from './types';

export type Route =
  | { kind: 'home' }
  | { kind: 'customer'; customerId: string }
  | { kind: 'contacts'; customerId: string }
  | { kind: 'series'; seriesId: string }
  | { kind: 'dashboard'; seriesId: string }
  | { kind: 'meetings'; seriesId: string }
  | { kind: 'meeting'; meetingId: string }
  | { kind: 'report'; meetingId: string }
  | { kind: 'settings' };

export type NodeIcon = 'customer' | 'contacts' | 'series' | 'dashboard' | 'meetings' | 'meeting' | 'archive';

export interface TreeNode {
  key: string;
  label: string;
  icon: NodeIcon;
  route: Route;
  /** Secondary text shown at the end of the row (short code, counts). */
  meta?: string;
  /** Icon color (the series color, or a softer mix of it for its meetings). */
  color?: string;
  /** A folder of older meetings: activating it opens or closes it, nothing else. */
  group?: boolean;
  children: TreeNode[];
}

export function routeKey(r: Route): string {
  switch (r.kind) {
    case 'home':
    case 'settings':
      return r.kind;
    case 'customer':
    case 'contacts':
      return `${r.kind}:${r.customerId}`;
    case 'series':
    case 'dashboard':
    case 'meetings':
      return `${r.kind}:${r.seriesId}`;
    case 'meeting':
    case 'report':
      return `${r.kind}:${r.meetingId}`;
  }
}

/** The sidebar node a route belongs to (a meeting's minutes live under the meeting). */
export function treeKeyFor(r: Route): string {
  return r.kind === 'report' ? `meeting:${r.meetingId}` : routeKey(r);
}

function node(route: Route, label: string, icon: NodeIcon, children: TreeNode[] = [], meta?: string) {
  return { key: routeKey(route), label, icon, route, meta, children };
}

/** Meetings always shown before older ones fold into year groups. */
export const RECENT_SHOWN = 3;

/**
 * A series' meetings (newest first) for the sidebar: everything upcoming plus
 * the last few, with older ones folded into collapsed groups by year.
 */
export function meetingNodes(
  seriesId: string,
  meetings: NavMeeting[],
  color: string,
  today: Date = new Date(),
  groupRoute: Route = { kind: 'meetings', seriesId },
): TreeNode[] {
  const todayIso = isoDate(today.toISOString());
  const leaf = (m: NavMeeting) => ({
    ...node({ kind: 'meeting', meetingId: m.id }, isoDate(m.scheduled_at), 'meeting'),
    color,
  });
  const upcoming = meetings.filter((m) => isoDate(m.scheduled_at) >= todayIso);
  const past = meetings.filter((m) => isoDate(m.scheduled_at) < todayIso);
  const older = past.slice(RECENT_SHOWN);
  // Folding one or two meetings saves nothing.
  if (older.length < 3) return meetings.map(leaf);
  const byYear = new Map<string, NavMeeting[]>();
  for (const m of older) {
    const y = isoDate(m.scheduled_at).slice(0, 4);
    byYear.set(y, [...(byYear.get(y) ?? []), m]);
  }
  const thisYear = String(today.getFullYear());
  const groups: TreeNode[] = [...byYear].map(([year, ms]) => ({
    key: `group:${seriesId}:${year}`,
    label: year === thisYear ? `Earlier in ${year}` : year,
    icon: 'archive',
    route: groupRoute,
    meta: String(ms.length),
    color,
    group: true,
    children: ms.map(leaf),
  }));
  return [...upcoming.map(leaf), ...past.slice(0, RECENT_SHOWN).map(leaf), ...groups];
}

export function buildTree(customers: NavCustomer[], today: Date = new Date()): TreeNode[] {
  return customers.map((c) =>
    node({ kind: 'customer', customerId: c.id }, c.name, 'customer', [
      node(
        { kind: 'contacts', customerId: c.id },
        'Contacts',
        'contacts',
        [],
        String(c.contact_count),
      ),
      ...c.series.filter((s) => !s.one_off).map((s) => {
        const strong = seriesColor(s.color);
        // Meetings wear a softer shade of the series color.
        const soft = `color-mix(in oklab, ${strong} 60%, var(--subtle))`;
        return {
          ...node({ kind: 'series', seriesId: s.id }, s.name, 'series', [
            node({ kind: 'dashboard', seriesId: s.id }, 'Dashboard', 'dashboard'),
            {
              ...node(
                { kind: 'meetings', seriesId: s.id },
                'Meetings',
                'meetings',
                meetingNodes(s.id, s.meetings, soft, today),
                String(s.meetings.length),
              ),
              color: strong,
            },
          ]),
          color: strong,
        };
      }),
      ...oneOffFolder(c, today),
    ], c.short_code),
  );
}

/** A customer's one-off meetings in one folder, without their hidden series. */
function oneOffFolder(c: NavCustomer, today: Date): TreeNode[] {
  const meetings = c.series
    .filter((s) => s.one_off)
    .flatMap((s) => s.meetings)
    .sort((a, b) => b.scheduled_at.localeCompare(a.scheduled_at));
  if (!meetings.length) return [];
  const key = `oneoffs:${c.id}`;
  return [
    {
      key,
      label: 'One-off meetings',
      icon: 'meetings',
      route: { kind: 'customer', customerId: c.id },
      meta: String(meetings.length),
      group: true,
      children: meetingNodes(key, meetings, 'var(--subtle)', today, { kind: 'customer', customerId: c.id }).map(titled),
    },
  ];

  // Unlike a series' meetings, one-offs differ: name them, date at the end.
  function titled(n: TreeNode): TreeNode {
    if (n.group) return { ...n, children: n.children.map(titled) };
    const m = n.route.kind === 'meeting' ? meetings.find((x) => x.id === (n.route as { meetingId: string }).meetingId) : undefined;
    return m ? { ...n, label: m.title, meta: n.label } : n;
  }
}

export interface VisibleNode {
  node: TreeNode;
  depth: number;
  parentKey: string | null;
}

/** Depth-first list of rows currently shown, given the expanded keys. */
export function visibleNodes(roots: TreeNode[], expanded: ReadonlySet<string>): VisibleNode[] {
  const out: VisibleNode[] = [];
  const walk = (nodes: TreeNode[], depth: number, parentKey: string | null) => {
    for (const n of nodes) {
      out.push({ node: n, depth, parentKey });
      if (n.children.length && expanded.has(n.key)) walk(n.children, depth + 1, n.key);
    }
  };
  walk(roots, 0, null);
  return out;
}

/** The chain of nodes from a root down to `key`, or [] if not found. */
export function pathTo(roots: TreeNode[], key: string): TreeNode[] {
  for (const n of roots) {
    if (n.key === key) return [n];
    const sub = pathTo(n.children, key);
    if (sub.length) return [n, ...sub];
  }
  return [];
}

export type TreeAction =
  | { type: 'focus'; key: string }
  | { type: 'expand'; key: string }
  | { type: 'collapse'; key: string }
  | { type: 'activate'; key: string };

/** WAI-ARIA tree keyboard behaviour, as a pure function of the visible rows. */
export function treeKeyAction(
  rows: VisibleNode[],
  focusedKey: string,
  key: string,
  expanded: ReadonlySet<string>,
): TreeAction | null {
  const i = rows.findIndex((r) => r.node.key === focusedKey);
  const row = rows[i];
  if (!row) return rows[0] ? { type: 'focus', key: rows[0].node.key } : null;
  const hasChildren = row.node.children.length > 0;
  const isOpen = expanded.has(row.node.key);
  const at = (j: number) => rows[j]?.node.key;

  switch (key) {
    case 'ArrowDown': {
      const k = at(i + 1);
      return k ? { type: 'focus', key: k } : null;
    }
    case 'ArrowUp': {
      const k = at(i - 1);
      return k ? { type: 'focus', key: k } : null;
    }
    case 'Home':
      return { type: 'focus', key: rows[0]!.node.key };
    case 'End':
      return { type: 'focus', key: rows[rows.length - 1]!.node.key };
    case 'ArrowRight':
      if (!hasChildren) return null;
      if (!isOpen) return { type: 'expand', key: row.node.key };
      return { type: 'focus', key: row.node.children[0]!.key };
    case 'ArrowLeft':
      if (hasChildren && isOpen) return { type: 'collapse', key: row.node.key };
      return row.parentKey ? { type: 'focus', key: row.parentKey } : null;
    case 'Enter':
    case ' ':
      return { type: 'activate', key: row.node.key };
    default:
      return null;
  }
}
