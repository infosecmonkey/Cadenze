import type { SearchFilterKind, SearchHit, SearchKind } from './types';

const MARK_START = String.fromCharCode(1);
const MARK_END = String.fromCharCode(2);

/** A snippet split at its start/end marks, for highlighting without HTML. */
export function snippetParts(snippet: string): { text: string; mark: boolean }[] {
  const parts: { text: string; mark: boolean }[] = [];
  let rest = snippet;
  while (rest) {
    const open = rest.indexOf(MARK_START);
    const close = open < 0 ? -1 : rest.indexOf(MARK_END, open);
    if (close < 0) {
      parts.push({ text: rest.split(MARK_START).join('').split(MARK_END).join(''), mark: false });
      break;
    }
    if (open > 0) parts.push({ text: rest.slice(0, open).split(MARK_END).join(''), mark: false });
    parts.push({ text: rest.slice(open + 1, close), mark: true });
    rest = rest.slice(close + 1);
  }
  return parts;
}

/** The first highlighted word, used to find a passage that has no time. */
export function firstMark(snippet: string): string | null {
  return snippetParts(snippet).find((p) => p.mark)?.text ?? null;
}

export interface HitGroup {
  key: string;
  meetingId: string | null;
  meetingAt: string | null;
  meetingTitle: string | null;
  seriesName: string;
  oneOff: boolean;
  customerName: string;
  hits: SearchHit[];
}

/** Hits grouped by meeting, newest meeting first; tasks with no meeting last. Order inside a group is kept. */
export function groupHits(hits: SearchHit[]): HitGroup[] {
  const groups = new Map<string, HitGroup>();
  for (const h of hits) {
    const key = h.meeting_id ?? `series:${h.series_id}`;
    let g = groups.get(key);
    if (!g) {
      g = {
        key,
        meetingId: h.meeting_id,
        meetingAt: h.meeting_at,
        meetingTitle: h.meeting_title,
        seriesName: h.series_name,
        oneOff: h.one_off,
        customerName: h.customer_name,
        hits: [],
      };
      groups.set(key, g);
    }
    g.hits.push(h);
  }
  return [...groups.values()].sort((a, b) => {
    if (!a.meetingAt) return b.meetingAt ? 1 : 0;
    if (!b.meetingAt) return -1;
    return b.meetingAt.localeCompare(a.meetingAt);
  });
}

/** Where to put the cursor in a transcript: the line at or after `at` seconds, else the first `term`. */
export function transcriptOffset(text: string, at: number | null, term: string | null): number {
  if (at !== null) {
    let offset = 0;
    for (const line of text.split('\n')) {
      const m = /^\[(\d+(?::\d+){1,2})\] /.exec(line);
      if (m?.[1]) {
        const secs = m[1].split(':').reduce((t, p) => t * 60 + Number(p), 0);
        if (secs >= at) return offset;
      }
      offset += line.length + 1;
    }
  }
  if (term) {
    const i = text.toLowerCase().indexOf(term.toLowerCase());
    if (i >= 0) return i;
  }
  return 0;
}

export const clock = (s: number) => {
  const h = Math.floor(s / 3600);
  const mm = String(Math.floor((s % 3600) / 60)).padStart(h ? 2 : 1, '0');
  const ss = String(Math.floor(s % 60)).padStart(2, '0');
  return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
};

export const KIND_LABEL: Record<SearchKind, string> = {
  task: 'Task',
  step: 'Next step',
  update: 'Update',
  note: 'Note',
  decision: 'Decision',
  summary: 'Summary',
  transcript: 'Transcript',
};

/** The filter chips, and the kinds each one searches. */
export const FILTERS: { id: string; label: string; kinds: SearchFilterKind[] }[] = [
  { id: 'tasks', label: 'Tasks', kinds: ['task', 'step', 'update'] },
  { id: 'notes', label: 'Notes', kinds: ['note'] },
  { id: 'decisions', label: 'Decisions', kinds: ['decision'] },
  { id: 'summaries', label: 'Summaries', kinds: ['summary'] },
  { id: 'transcripts', label: 'Transcripts', kinds: ['transcript'] },
  { id: 'manual', label: 'Manual', kinds: ['help'] },
];

/** An answer's text split at its citations, `[2]` → { cite: 2 }. */
export function answerParts(text: string): { text: string; cite?: number }[] {
  const parts: { text: string; cite?: number }[] = [];
  const re = /\[(\d+)\]/g;
  let last = 0;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    if (m.index > last) parts.push({ text: text.slice(last, m.index) });
    parts.push({ text: m[0], cite: Number(m[1]) });
    last = m.index + m[0].length;
  }
  if (last < text.length) parts.push({ text: text.slice(last) });
  return parts;
}

/** Questions about task counts, which the dashboard answers exactly. */
export const isTaskCount = (q: string) => /\bhow many\b.*\b(tasks?|action items?)\b|\b(count|number) of (open |closed )?(tasks|action items)\b/i.test(q);
