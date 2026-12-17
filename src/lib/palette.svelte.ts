export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  /** Shortcut shown on the right, e.g. "T". */
  hint?: string;
  run: () => void;
}

/** Open state for the command palette and help overlay, plus the actions the
 *  current view contributes (the meeting workspace registers its own). */
class Palette {
  open = $state(false);
  helpOpen = $state(false);
  /** The global "Import a Cadenze bundle" dialog. */
  importOpen = $state(false);
  contextual = $state.raw<PaletteCommand[]>([]);
}

export const palette = new Palette();
