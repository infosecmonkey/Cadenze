import { api } from './api';
import type { Team } from './types';

/** Your company (Settings → Your company), which names the Internal side. */
class Company {
  name = $state('');

  async load() {
    try {
      this.name = (await api.getSettings()).company_name ?? '';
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
