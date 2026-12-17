export const isMac = typeof navigator !== 'undefined' && navigator.userAgent.includes('Mac');
export const MOD = isMac ? '⌘' : 'Ctrl';

// Inputs you can't type into; shortcuts stay live while they have focus
// (e.g. after ticking someone off in roll call).
const NON_TEXT_INPUTS = new Set(['checkbox', 'radio', 'button', 'submit', 'reset', 'range', 'color', 'file']);

/** True when a keystroke belongs to a text field rather than to a shortcut. */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!target || typeof (target as Element).closest !== 'function') return false;
  const el = (target as Element).closest('input, textarea, select, [contenteditable="true"]');
  if (!el) return false;
  return !(el instanceof HTMLInputElement && NON_TEXT_INPUTS.has(el.type));
}

/** Single-key shortcuts fire only with no modifiers, outside text fields and dialogs. */
export function isPlainShortcut(e: KeyboardEvent): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey || e.defaultPrevented) return false;
  if (isTypingTarget(e.target)) return false;
  if (typeof document !== 'undefined' && document.querySelector('dialog[open]')) return false;
  return true;
}
