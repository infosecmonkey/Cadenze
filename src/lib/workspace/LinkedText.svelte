<script lang="ts" module>
  // Task keys like HIG-0010 (short code, a dash, the number).
  const KEY = /\b([A-Z][A-Z0-9]{1,9}-\d{3,})\b/g;

  export function splitKeys(text: string): { text: string; key: boolean }[] {
    const out: { text: string; key: boolean }[] = [];
    let last = 0;
    for (const m of text.matchAll(KEY)) {
      if (m.index > last) out.push({ text: text.slice(last, m.index), key: false });
      out.push({ text: m[1]!, key: true });
      last = m.index + m[0].length;
    }
    if (last < text.length) out.push({ text: text.slice(last), key: false });
    return out;
  }
</script>

<script lang="ts">
  // Text with task keys turned into links to their task.
  let { text, onkey }: { text: string; onkey: (key: string) => void } = $props();
  const parts = $derived(splitKeys(text));
</script>

{#each parts as p, i (i)}{#if p.key}<button
      type="button"
      tabindex="-1"
      class="font-medium text-accent hover:underline"
      title="Open {p.text}"
      onclick={(e) => {
        e.stopPropagation();
        onkey(p.text);
      }}>{p.text}</button
    >{:else}{p.text}{/if}{/each}
