import { helpFor, type HelpPlace } from './help';
import { nav } from './state.svelte';

/** The Help panel: open or not, and where in the manual. */
class HelpState {
  open = $state(false);
  place = $state<HelpPlace>({ page: 'README' });
  /** Bumped on every show, so the panel scrolls even to the same heading. */
  shown = $state(0);
  /** A more specific place than the screen's, set while e.g. a task is open. */
  context = $state<HelpPlace | null>(null);

  /** Where help for what's on screen now is. */
  here(): HelpPlace {
    return this.context ?? helpFor(nav.route);
  }

  show(place: HelpPlace = this.here()) {
    this.place = place;
    this.open = true;
    this.shown++;
  }

  toggle() {
    if (this.open) this.open = false;
    else this.show();
  }
}

export const help = new HelpState();
