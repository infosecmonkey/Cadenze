// Small, pure helpers for the dashboard charts (tested in chart.test.ts).

/** A round axis maximum at or above `max` (1, 2, 5 × 10^n), never below 4. */
export function niceMax(max: number): number {
  if (max <= 4) return 4;
  const pow = 10 ** Math.floor(Math.log10(max));
  for (const step of [1, 2, 5, 10]) {
    if (step * pow >= max) return step * pow;
  }
  return 10 * pow;
}

/** Integer ticks from 0 to `top` in `count` equal steps (top is a nice max). */
export function ticks(top: number, count = 4): number[] {
  const step = top / count;
  return Array.from({ length: count + 1 }, (_, i) => Math.round(i * step));
}

/** X position of point `i` of `n` across `width` with `pad` on both sides. */
export function xAt(i: number, n: number, width: number, pad: number): number {
  if (n <= 1) return width / 2;
  return pad + (i * (width - 2 * pad)) / (n - 1);
}

/** The index whose X is closest to `x`: the crosshair snaps to it. */
export function nearestIndex(x: number, n: number, width: number, pad: number): number {
  if (n <= 1) return 0;
  const raw = ((x - pad) / (width - 2 * pad)) * (n - 1);
  return Math.max(0, Math.min(n - 1, Math.round(raw)));
}

/** Share of `total` as a 0–1 fraction (0 when there is nothing). */
export function share(n: number, total: number): number {
  return total > 0 ? n / total : 0;
}
