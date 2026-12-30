import { MOD } from './keys';

// The single list behind the "?" overlay. Add a row here whenever a shortcut
// is added, so the help never drifts from the app.
export interface Shortcut {
  keys: string[];
  label: string;
}

export interface ShortcutGroup {
  title: string;
  items: Shortcut[];
}

export const SHORTCUTS: ShortcutGroup[] = [
  {
    title: 'Anywhere',
    items: [
      { keys: [MOD, 'K'], label: 'Command palette: jump anywhere, run any action' },
      { keys: ['⌥', 'A'], label: 'In the palette: this customer only, or all customers' },
      { keys: ['?'], label: 'Show this help' },
      { keys: [MOD, '?'], label: 'Help: the manual, open at this screen (also F1)' },
    ],
  },
  {
    title: 'Sidebar',
    items: [
      { keys: ['↑', '↓'], label: 'Move' },
      { keys: ['→'], label: 'Expand, or step into' },
      { keys: ['←'], label: 'Collapse, or go to parent' },
      { keys: ['Home', 'End'], label: 'First / last row' },
      { keys: ['Enter'], label: 'Open' },
    ],
  },
  {
    title: 'Meeting',
    items: [
      { keys: ['T'], label: 'New task' },
      { keys: ['N'], label: 'New note' },
      { keys: ['D'], label: 'New decision' },
      { keys: ['U'], label: 'Add an update (with % complete) to the selected task' },
      { keys: ['J', 'K'], label: 'Select next / previous item' },
      { keys: ['E'], label: 'Expand or collapse the selected item (or → / ← in the feed)' },
      { keys: ['Shift', 'E'], label: 'Expand or collapse every item' },
      { keys: ['Enter'], label: 'Edit the selected item, right under it' },
      { keys: ['R'], label: 'Show or hide roll call' },
      { keys: ['/'], label: 'Chat: search tasks, notes, decisions and transcripts (Esc closes it, ↓ moves to the results)' },
      { keys: ['Esc'], label: 'Save and close the editor (Done), back to the list; or leave the entry bar' },
      { keys: ['Esc'], label: 'In the list: collapse the open card' },
      { keys: [MOD, 'Enter'], label: 'In an editor: save and close (Done)' },
    ],
  },
  {
    title: 'Entry bar',
    items: [
      { keys: ['Enter'], label: 'Task: save and open its details (multi-task entry: save and type the next)' },
      { keys: ['Shift', 'Enter'], label: 'Task: the other of the two' },
      { keys: ['Enter'], label: 'Note, decision, update: save and keep typing' },
      { keys: ['Shift', 'Enter'], label: 'Decision: save and open its editor (notes: new line)' },
      { keys: ['Tab'], label: 'Move to % complete (updates)' },
    ],
  },
  {
    title: 'Assignee and tag pickers',
    items: [
      { keys: ['↑', '↓'], label: 'Move through matches' },
      { keys: ['Enter'], label: 'Add: the first person is primary, later ones secondary' },
      { keys: ['Backspace'], label: 'Remove the last one (when the field is empty)' },
    ],
  },
  {
    title: 'Dialogs',
    items: [
      { keys: ['Tab', 'Shift', 'Tab'], label: 'Move between fields' },
      { keys: ['Enter'], label: 'Save' },
      { keys: [MOD, 'Enter'], label: 'Save from a multi-line field' },
      { keys: ['Esc'], label: 'Cancel' },
    ],
  },
];
