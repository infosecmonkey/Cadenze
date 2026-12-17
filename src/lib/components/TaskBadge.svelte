<script lang="ts" module>
  import { taskStatusLabel, type Level, type TaskStatus } from '../types';
  import type { ItemKind } from '../feed';

  // Color is always paired with a glyph and text for color-blind legibility.
  export const STATUS_STYLE: Record<TaskStatus, { cls: string; glyph: string }> = {
    Open: { cls: 'bg-surface-2 text-muted', glyph: '○' },
    InProgress: { cls: 'bg-sky-500/12 text-sky-700 dark:text-sky-300', glyph: '◐' },
    Pending: { cls: 'bg-violet-500/12 text-violet-700 dark:text-violet-300', glyph: '‖' },
    Delayed: { cls: 'bg-orange-500/15 text-orange-700 dark:text-orange-300', glyph: '!' },
    Closed: { cls: 'bg-success-soft text-success', glyph: '✓' },
  };

  export const LEVEL_STYLE: Record<Level, { cls: string; glyph: string }> = {
    Low: { cls: 'bg-surface-2 text-muted', glyph: '▁' },
    Medium: { cls: 'bg-sky-500/12 text-sky-700 dark:text-sky-300', glyph: '▃' },
    High: { cls: 'bg-amber-500/15 text-amber-700 dark:text-amber-300', glyph: '▅' },
    Critical: { cls: 'bg-danger-soft text-danger', glyph: '▇' },
  };

  export const KIND_STYLE: Record<ItemKind, { cls: string; glyph: string; label: string }> = {
    task: { cls: 'bg-sky-500/12 text-sky-700 dark:text-sky-300', glyph: '☐', label: 'Task' },
    note: { cls: 'bg-surface-2 text-muted', glyph: '✎', label: 'Note' },
    decision: { cls: 'bg-violet-500/12 text-violet-700 dark:text-violet-300', glyph: '◆', label: 'Decision' },
  };
</script>

<script lang="ts">
  type Props =
    | { status: TaskStatus; level?: never; kind?: never; prefix?: never }
    | { level: Level; prefix: string; status?: never; kind?: never }
    | { kind: ItemKind; status?: never; level?: never; prefix?: never };
  let props: Props = $props();

  const style = $derived.by(() => {
    if (props.status) return { ...STATUS_STYLE[props.status], label: taskStatusLabel(props.status) };
    if (props.level) return { ...LEVEL_STYLE[props.level], label: `${props.prefix} ${props.level}` };
    return KIND_STYLE[props.kind!];
  });
</script>

<span class="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-semibold whitespace-nowrap {style.cls}">
  <span aria-hidden="true" class="text-[10px] leading-none">{style.glyph}</span>{style.label}
</span>
