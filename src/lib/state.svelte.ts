import { SvelteSet } from 'svelte/reactivity';
import { api } from './api';
import { buildTree, pathTo, treeKeyFor, type Route } from './tree';
import { errorMessage, type NavCustomer } from './types';

const EXPANDED_STORAGE_KEY = 'cadenze.sidebar.expanded';

function loadExpanded(): string[] {
  try {
    const raw = localStorage.getItem(EXPANDED_STORAGE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((k) => typeof k === 'string') : [];
  } catch {
    return [];
  }
}

/** Current route, sidebar data and which sidebar branches are open. */
class AppNav {
  route = $state<Route>({ kind: 'home' });
  /** A task to select once the meeting being opened has loaded (from a task key link). */
  pendingTask = $state<string | null>(null);
  /** A feed item (`note:id`, `decision:id`) to select once its meeting has loaded (from search). */
  pendingItem = $state<string | null>(null);
  /** Where to put the cursor once the transcript opens (from search): a time, or else a word. */
  pendingTranscript = $state<{ at: number | null; term: string | null } | null>(null);
  /** Bumped when a meeting was stopped from outside its page (the idle guard). */
  externalStop = $state(0);
  customers = $state<NavCustomer[]>([]);
  loaded = $state(false);
  expanded = new SvelteSet<string>(loadExpanded());
  tree = $derived(buildTree(this.customers));

  async refresh() {
    try {
      this.customers = await api.navTree();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      this.loaded = true;
    }
  }

  /** Navigates and opens every ancestor so the target is visible. */
  go(route: Route) {
    this.route = route;
    const path = pathTo(this.tree, treeKeyFor(route));
    for (const n of path.slice(0, -1)) this.expanded.add(n.key);
    this.persist();
  }

  setExpanded(key: string, open: boolean) {
    if (open) this.expanded.add(key);
    else this.expanded.delete(key);
    this.persist();
  }

  private persist() {
    try {
      localStorage.setItem(EXPANDED_STORAGE_KEY, JSON.stringify([...this.expanded]));
    } catch {
      // Storage unavailable; the sidebar simply starts collapsed next time.
    }
  }
}

export interface Toast {
  id: number;
  kind: 'success' | 'error';
  message: string;
  /** A button on the toast, e.g. Undo. */
  action?: { label: string; run: () => void };
}

class Toasts {
  items = $state<Toast[]>([]);
  private nextId = 1;

  private push(kind: Toast['kind'], message: string, action?: Toast['action']) {
    const id = this.nextId++;
    this.items.push({ id, kind, message, action });
    // Long enough to reach an Undo.
    setTimeout(() => this.dismiss(id), action ? 8000 : kind === 'error' ? 6000 : 3000);
  }
  success(message: string, action?: Toast['action']) {
    this.push('success', message, action);
  }
  error(message: string) {
    this.push('error', message);
  }
  dismiss(id: number) {
    this.items = this.items.filter((t) => t.id !== id);
  }
}

export const toast = new Toasts();
export const nav = new AppNav();
