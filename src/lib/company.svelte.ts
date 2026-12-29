import { api } from './api';
import type { Team } from './types';

/** Your company (Settings → Your company), which names the Internal side. */
class Company {
  name = $state('');
  /** Settings → Tasks: the time a new due date gets. */
  defaultDueTime = $state('09:00');

  async load() {
    try {
      const s = await api.getSettings();
      this.name = s.company_name ?? '';
      this.defaultDueTime = s.tasks?.default_due_time || '09:00';
    } catch {
      // Settings unreadable: the side is just called "Internal".
    }
  }
}

export const company = new Company();

/** How a side reads: your company's name for Internal, when one is set. */
export function sideLabel(team: Team, name = company.name): string {
  return team === 'Internal' ? name.trim() || 'Internal' : team;
}
