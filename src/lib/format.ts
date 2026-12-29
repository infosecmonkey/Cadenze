const pad = (n: number) => String(n).padStart(2, '0');

/** `YYYY-MM-DD` in local time, as the sidebar shows meetings. */
export function isoDate(iso: string): string {
  const d = new Date(iso);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Value for an `<input type="datetime-local">` (local time, minute precision). */
export function toLocalInput(iso: string): string {
  const d = new Date(iso);
  return `${isoDate(iso)}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Parses a `datetime-local` value into a UTC ISO string, or null if invalid. */
export function fromLocalInput(value: string): string | null {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(value)) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

/** The next whole hour from `now`, a sensible default for a new meeting. */
export function nextHour(now = new Date()): string {
  const d = new Date(now);
  d.setMinutes(0, 0, 0);
  d.setHours(d.getHours() + 1);
  return d.toISOString();
}

export function formatDateTime(iso: string): string {
  return new Date(iso).toLocaleString(undefined, {
    weekday: 'short',
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  });
}

/** "Nov 23, 2026" or, with a time, "Nov 23, 2026, 9:00 AM". */
export function formatDue(date: string, time: string | null): string {
  if (!time) return formatDate(`${date}T12:00:00`);
  return new Date(`${date}T${time}:00`).toLocaleString(undefined, { year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
}

export function formatDate(iso: string): string {
  return new Date(iso).toLocaleDateString(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
}
