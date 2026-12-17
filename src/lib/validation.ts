// Client-side checks that mirror src-tauri/src/util.rs so forms can show errors
// before a round trip. The backend remains the authority.

const STOP_WORDS = new Set(['the', 'inc', 'llc', 'ltd', 'corp', 'co', 'and', 'of', 'group']);

export function normalizeShortCode(value: string): string {
  return value.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 10);
}

export function isValidShortCode(value: string): boolean {
  return /^[A-Z0-9]{2,10}$/.test(value);
}

/**
 * Suggests a short code from a customer name: the first meaningful word if it
 * is short enough, otherwise its first four letters; initials for long names.
 */
export function suggestShortCode(name: string): string {
  const words = name
    .split(/[^A-Za-z0-9]+/)
    .filter((w) => w && !STOP_WORDS.has(w.toLowerCase()));
  const first = words[0];
  if (!first) return '';
  if (words.length >= 3) {
    const initials = normalizeShortCode(words.map((w) => w[0]).join(''));
    if (initials.length >= 3) return initials.slice(0, 5);
  }
  const code = normalizeShortCode(first);
  return code.length <= 6 ? code : code.slice(0, 4);
}

export function isValidEmail(value: string): boolean {
  const v = value.trim();
  if (!v) return true;
  return /^[^\s@]+@[^\s@]+\.[^\s@.]+$/.test(v) && !v.split('@')[1]!.startsWith('.');
}
