import { describe, expect, it } from 'vitest';
import { fuzzyFilter, fuzzyScore } from './fuzzy';

describe('fuzzy', () => {
  it('matches subsequences and rejects others', () => {
    expect(fuzzyScore('qbr', 'Quarterly Business Review')).toBeGreaterThan(0);
    expect(fuzzyScore('xyz', 'Quarterly Business Review')).toBe(-1);
    expect(fuzzyScore('', 'anything')).toBe(0);
  });

  it('ranks word starts and runs above scattered matches', () => {
    const items = ['Dashboard', 'Dana Whitfield', 'Add decision'];
    expect(fuzzyFilter(items, 'dana', (s) => s)[0]).toBe('Dana Whitfield');
    expect(fuzzyFilter(items, 'dec', (s) => s)[0]).toBe('Add decision');
  });

  it('returns everything for an empty query', () => {
    expect(fuzzyFilter(['b', 'a'], ' ', (s) => s)).toEqual(['b', 'a']);
  });
});
