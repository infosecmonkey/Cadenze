import { describe, expect, it } from 'vitest';
import { nearestIndex, niceMax, share, ticks, xAt } from './chart';

describe('chart helpers', () => {
  it('rounds the axis maximum up to a nice number', () => {
    expect(niceMax(0)).toBe(4);
    expect(niceMax(3)).toBe(4);
    expect(niceMax(7)).toBe(10);
    expect(niceMax(13)).toBe(20);
    expect(niceMax(48)).toBe(50);
    expect(niceMax(51)).toBe(100);
  });

  it('makes integer ticks', () => {
    expect(ticks(4)).toEqual([0, 1, 2, 3, 4]);
    expect(ticks(20)).toEqual([0, 5, 10, 15, 20]);
  });

  it('places and snaps points', () => {
    expect(xAt(0, 5, 420, 10)).toBe(10);
    expect(xAt(4, 5, 420, 10)).toBe(410);
    expect(xAt(0, 1, 420, 10)).toBe(210);
    expect(nearestIndex(10, 5, 420, 10)).toBe(0);
    expect(nearestIndex(118, 5, 420, 10)).toBe(1);
    expect(nearestIndex(-50, 5, 420, 10)).toBe(0);
    expect(nearestIndex(999, 5, 420, 10)).toBe(4);
  });

  it('computes shares safely', () => {
    expect(share(1, 4)).toBe(0.25);
    expect(share(3, 0)).toBe(0);
  });
});
