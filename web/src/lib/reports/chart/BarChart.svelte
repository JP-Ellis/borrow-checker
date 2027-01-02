<script lang="ts">
import type { ChartScale } from '#lib/wasm.ts';
import { barRects, plotY } from './geometry.ts';

interface Props {
  /** The text alternative. */
  label: string;
  scale: ChartScale;
  stacked: boolean;
  /** A CSS colour per series. */
  colours: readonly string[];
}

/** Vertical bars. A line in the surface colour parts two that stand side by side. */
const { label, scale, stacked, colours }: Props = $props();

const rects = $derived(barRects(scale, stacked));
</script>

<svg viewBox="0 0 100 60" preserveAspectRatio="none" role="img" aria-label={label}>
  {#each rects as { series, x, y, width, height }, i (i)}
    <rect {x} {y} {width} {height} style:fill={colours[series]} />
  {/each}
  {#if !stacked}
    {#each rects as { series, x }, i (i)}
      {#if series > 0}
        <line class="gap" x1={x} x2={x} y1={plotY(1)} y2={plotY(0)} />
      {/if}
    {/each}
  {/if}
  <line class="zero" x1="0" x2="100" y1={plotY(scale.zero)} y2={plotY(scale.zero)} />
</svg>

<style lang="scss">
@use 'chart';

svg { @include chart.plot; }
.gap { @include chart.gap; }
.zero { @include chart.zero; }
</style>
