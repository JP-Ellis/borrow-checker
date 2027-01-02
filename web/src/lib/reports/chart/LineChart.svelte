<script lang="ts">
import type { ChartScale } from '#lib/wasm.ts';
import { areaPoints, lineDash, linePoints, plotY } from './geometry.ts';

interface Props {
  /** The text alternative. */
  label: string;
  scale: ChartScale;
  /** Whether each series is shaded down to the zero line. */
  filled: boolean;
  /** A CSS colour per series. */
  colours: readonly string[];
}

/** A line per series, each with its own dashes. */
const { label, scale, filled, colours }: Props = $props();
</script>

<svg viewBox="0 0 100 60" preserveAspectRatio="none" role="img" aria-label={label}>
  {#if filled}
    {#each scale.spans as spans, i (i)}
      <polygon points={areaPoints(spans, scale.zero)} style:fill={colours[i]} />
    {/each}
  {/if}
  <line class="zero" x1="0" x2="100" y1={plotY(scale.zero)} y2={plotY(scale.zero)} />
  {#each scale.spans as spans, i (i)}
    <polyline points={linePoints(spans)} style:stroke={colours[i]} stroke-dasharray={lineDash(i)} />
  {/each}
</svg>

<style lang="scss">
@use 'chart';

svg { @include chart.plot; }
.zero { @include chart.zero; }
polygon { fill-opacity: 0.15; }

polyline {
  fill: none;
  stroke-width: 2;
  stroke-linejoin: round;
  vector-effect: non-scaling-stroke;
}
</style>
