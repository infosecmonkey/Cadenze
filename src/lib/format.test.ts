import { describe, expect, it } from 'vitest';
import { fromLocalInput, isoDate, nextHour, toLocalInput } from './format';

describe('format', () => {
  it('round-trips datetime-local values', () => {
    const iso = new Date(2026, 9, 15, 10, 30).toISOString();
    expect(toLocalInput(iso)).toBe('2026-10-15T10:30');
    expect(fromLocalInput(toLocalInput(iso))).toBe(iso);
  });

  it('rejects malformed datetime-local values', () => {
    expect(fromLocalInput('')).toBeNull();
    expect(fromLocalInput('2026-10-15')).toBeNull();
    expect(fromLocalInput('2026-13-45T99:99')).toBeNull();
  });

  it('formats local dates as YYYY-MM-DD', () => {
    expect(isoDate(new Date(2026, 6, 4, 23, 59).toISOString())).toBe('2026-07-04');
  });

  it('rounds up to the next hour', () => {
    const next = new Date(nextHour(new Date(2026, 9, 15, 10, 30)));
    expect([next.getHours(), next.getMinutes(), next.getSeconds()]).toEqual([11, 0, 0]);
  });
});
