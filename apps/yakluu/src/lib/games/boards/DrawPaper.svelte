<script lang="ts">
  // A drawing, or as much of it as `upto` points.
  import { colorOf, HIGH, lineOf, PAPER, widthOf, WIDE, type Stroke } from "../words/ink";

  let { strokes, upto = Infinity, label }: { strokes: Stroke[]; upto?: number; label: string } = $props();
  const shown = $derived.by(() => {
    let left = upto;
    const out: { stroke: Stroke; count: number }[] = [];
    for (const stroke of strokes) {
      if (left <= 0) break;
      out.push({ stroke, count: left });
      left -= stroke.points.length / 2;
    }
    return out;
  });
</script>

<svg viewBox="0 0 {WIDE} {HIGH}" role="img" aria-label={label} style:background={PAPER}>
  {#each shown as { stroke, count }, i (i)}<path d={lineOf(stroke.points, count)} stroke={colorOf(stroke)} stroke-width={widthOf(stroke)} />{/each}
</svg>

<style>
  svg { display: block; width: 100%; aspect-ratio: 4 / 3; border-radius: 12px; pointer-events: none; }
  path { fill: none; stroke-linecap: round; stroke-linejoin: round; }
</style>
