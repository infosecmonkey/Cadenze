import { describe, expect, it } from 'vitest';
import { answerParts, clock, firstMark, groupHits, isTaskCount, snippetParts, transcriptOffset } from './search';
import type { SearchHit } from './types';

const hit = (over: Partial<SearchHit>): SearchHit => ({
  kind: 'note',
  row_id: 'r',
  meeting_id: 'm1',
  meeting_title: 'Weekly',
  meeting_at: '2026-01-01T10:00:00Z',
  task_id: null,
  task_key: null,
  task_title: null,
  series_id: 's1',
  series_name: 'QBR',
  one_off: false,
  customer_id: 'c1',
  customer_name: 'Acme Logistics',
  at_s: null,
  snippet: '',
  ...over,
});

describe('search helpers', () => {
  it('splits snippets at their marks', () => {
    expect(snippetParts('They run \u0001340\u0002 \u0001devices\u0002…')).toEqual([
      { text: 'They run ', mark: false },
      { text: '340', mark: true },
      { text: ' ', mark: false },
      { text: 'devices', mark: true },
      { text: '…', mark: false },
    ]);
    expect(snippetParts('<b>plain</b>')).toEqual([{ text: '<b>plain</b>', mark: false }]);
    expect(firstMark('a \u0001Twelve\u0002 sites')).toBe('Twelve');
    expect(firstMark('none')).toBeNull();
  });

  it('groups by meeting, newest first, tasks without a meeting last', () => {
    const groups = groupHits([
      hit({ row_id: 'a', meeting_id: 'old', meeting_at: '2026-01-01T10:00:00Z' }),
      hit({ row_id: 'b', meeting_id: null, meeting_at: null, kind: 'task' }),
      hit({ row_id: 'c', meeting_id: 'new', meeting_at: '2026-03-01T10:00:00Z' }),
      hit({ row_id: 'd', meeting_id: 'old', meeting_at: '2026-01-01T10:00:00Z' }),
    ]);
    expect(groups.map((g) => g.key)).toEqual(['new', 'old', 'series:s1']);
    expect(groups[1]?.hits.map((h) => h.row_id)).toEqual(['a', 'd']);
  });

  it('finds the transcript line for a time, or else the word', () => {
    const t = '[00:00] A: Hello\n[01:05] B: We run 340 devices\n[1:00:10] A: Bye';
    expect(transcriptOffset(t, 65, null)).toBe(t.indexOf('[01:05]'));
    expect(transcriptOffset(t, 70, null)).toBe(t.indexOf('[1:00:10]'));
    expect(transcriptOffset('plain text about devices', null, 'Devices')).toBe(17);
    expect(transcriptOffset('plain', null, 'zebra')).toBe(0);
  });

  it('formats times', () => {
    expect(clock(65)).toBe('1:05');
    expect(clock(3610)).toBe('1:00:10');
  });
});

describe('answers', () => {
  it('splits an answer at its citations', () => {
    expect(answerParts('They run 340 [1][3].')).toEqual([{ text: 'They run 340 ' }, { text: '[1]', cite: 1 }, { text: '[3]', cite: 3 }, { text: '.' }]);
    expect(answerParts('Not found in these meetings.')).toEqual([{ text: 'Not found in these meetings.' }]);
  });
  it('spots questions about task counts', () => {
    expect(isTaskCount('How many tasks are still open?')).toBe(true);
    expect(isTaskCount('number of closed tasks')).toBe(true);
    expect(isTaskCount('How many devices do they have?')).toBe(false);
  });
});
