<script lang="ts">
import { pieSlices, splitSegments, visibleShares } from './geometry.ts';

interface Props {
  /** The text alternative. */
  label: string;
  /** Fractions that add up to 1. */
  shares: readonly number[];
  /** Whether the shares are slices of a pie. They are segments of a bar otherwise. */
  pie: boolean;
  /** A CSS colour per share. */
  colours: readonly string[];
}

/** One whole, divided. A line in the surface colour parts two shares. */
const { label, shares, pie, colours }: Props = $props();

const drawn = $derived(visibleShares(shares));
const segments = $derived(splitSegments(drawn));
</script>

{#if pie}
  <svg
    class="pie"
    viewBox="0 0 100 60"
    preserveAspectRatio="xMidYMid meet"
    role="img"
    aria-label={label}
  >
    {#each pieSlices(drawn) as d, i (i)}
      <path class="gap" {d} style:fill={colours[i]} />
    {/each}
  </svg>
{:else}
  <svg class="bar" viewBox="0 0 100 1" preserveAspectRatio="none" role="img" aria-label={label}>
    {#each segments as { x, width }, i (i)}
      <rect {x} y="0" {width} height="1" style:fill={colours[i]} />
    {/each}
    {#each segments as { x, width }, i (i)}
      {#if x > 0 && width > 0}
        <line class="gap" x1={x} x2={x} y1="0" y2="1" />
      {/if}
    {/each}
  </svg>
{/if}

<style lang="scss">
@use 'chart';

svg { display: block; }
.gap { @include chart.gap; }

.pie {
  width: 300px;
  max-width: 100%;
}

.bar {
  width: 100%;
  height: 28px;
}
</style>
