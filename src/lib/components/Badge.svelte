<script lang="ts" module>
  import type { MeetingStatus, Team } from '../types';

  // Every badge pairs color with a glyph and text so it reads without color.
  export const TEAM_STYLE: Record<Team, { cls: string; fg: string; glyph: string }> = {
    Customer: {
      cls: 'bg-sky-500/12 text-sky-700 dark:text-sky-300',
      fg: 'text-sky-600 dark:text-sky-300',
      glyph: '●',
    },
    Internal: { cls: 'bg-accent-soft text-accent', fg: 'text-accent', glyph: '◆' },
    Partner: {
      cls: 'bg-violet-500/12 text-violet-700 dark:text-violet-300',
      fg: 'text-violet-600 dark:text-violet-300',
      glyph: '▲',
    },
  };

  export const STATUS_STYLE: Record<MeetingStatus, { cls: string; glyph: string; label: string }> = {
    Planned: { cls: 'bg-surface-2 text-muted', glyph: '○', label: 'Planned' },
    InProgress: {
      cls: 'bg-amber-500/15 text-amber-700 dark:text-amber-300',
      glyph: '◐',
      label: 'In progress',
    },
    Completed: { cls: 'bg-success-soft text-success', glyph: '✓', label: 'Completed' },
  };
</script>

<script lang="ts">
  import { sideLabel } from '../company.svelte';

  type Props = { team: Team; status?: never } | { status: MeetingStatus; team?: never };
  let props: Props = $props();

  const style = $derived(
    props.team
      ? { ...TEAM_STYLE[props.team], label: sideLabel(props.team) }
      : STATUS_STYLE[props.status!],
  );
</script>

<span
  class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-semibold {style.cls}"
>
  <span aria-hidden="true" class="text-[9px]">{style.glyph}</span>{style.label}
</span>
