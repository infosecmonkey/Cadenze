/**
 * Subsequence match score, or -1 for no match. Rewards consecutive characters
 * and matches at word starts, so "qbr" ranks "Quarterly Business Review" high.
 */
export function fuzzyScore(query: string, text: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const t = text.toLowerCase();
  let score = 0;
  let ti = 0;
  let prev = -2;
  for (const ch of q) {
    if (ch === ' ') continue;
    const found = t.indexOf(ch, ti);
    if (found < 0) return -1;
    const atWordStart = found === 0 || /[\s\-_/›·.]/.test(t[found - 1]!);
    score += 1 + (found === prev + 1 ? 3 : 0) + (atWordStart ? 4 : 0);
    prev = found;
    ti = found + 1;
  }
  // Prefer shorter texts among equal matches.
  return score - t.length * 0.01;
}

export function fuzzyFilter<T>(items: T[], query: string, text: (item: T) => string): T[] {
  if (!query.trim()) return items;
  return items
    .map((item) => ({ item, score: fuzzyScore(query, text(item)) }))
    .filter((x) => x.score >= 0)
    .sort((a, b) => b.score - a.score)
    .map((x) => x.item);
}
